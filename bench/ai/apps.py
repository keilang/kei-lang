"""Tasks in which a model writes a whole program: the part of score.py for
bench/ai/apps/.

A task is a folder `apps/NN-name/`. `task.md` describes the program without
naming a language, so that the same task can be given in Kei, Go and Rust.
`ref/` holds a reference in Kei and in Go. `tests.py` runs a program and checks
what it does; it knows nothing of the language either. A test marked `@shown`
is one that the model may run while it works; the others are hidden.
`wrong.json` lists mistakes to make in a reference, with tests that must notice.
A task that asks for a change of a program has a file `start`, which names the
folder of that program.

An answer is one source file. It passes when it builds and passes every test.
A Kei answer must also be accepted by `kei cert --strict`, without escapes; a
server may run forever (`decreases *`).

  apps.py prompt TASK [LANGUAGE]
                          what a model is asked (kei, go or rust)
  apps.py test TASK FILE [--shown] [--only NAME] [--json]
                          build FILE (.kei, .go or .rs) and run the tests
  apps.py score TASK FILE the same, and `kei cert --strict` for Kei
  apps.py selftest [TASK...]
                          every reference passes, and the tests notice every
                          mistake in wrong.json

The program under test gets an empty directory, no environment to speak of
and its own process group, which is killed at the end. On macOS it runs in a
sandbox as well (`confined`). On Linux it does not: run answers of a model in
a machine or a container that holds nothing else.
"""

import argparse
import contextlib
import fcntl
import functools
import importlib.util
import json
import os
import pwd
import re
import resource
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import traceback

import score as scorer

HERE = os.path.dirname(os.path.abspath(__file__))
APPS = os.path.join(HERE, "apps")
LANGUAGES = {"kei": ".kei", "go": ".go", "rust": ".rs"}
# what a server or a program that talks over a channel cannot do without
ALLOWED_ESCAPES = ("diverging_loop",)
BUILD_SECONDS = 600
MB = 1 << 20


class Failed(Exception):
    """What a program did wrong, in words that a model can use."""


def expect(ok, why):
    if not ok:
        raise Failed(why)


def short(x, n=200):
    text = x if isinstance(x, str) else repr(x)
    return text if len(text) <= n else text[:n] + f"... ({len(text)} characters)"


def expect_equal(got, want, what):
    expect(got == want, f"{what}: got {short(repr(got))}, expected {short(repr(want))}")


# --- building ----------------------------------------------------------------


def language_of(path):
    for name, ext in LANGUAGES.items():
        if path.endswith(ext):
            return name
    sys.exit(f"apps.py: {path} is not a .kei, .go or .rs file")


def command(args, cwd, env=None):
    """Exit status and output of a build step, which may not take forever."""
    p = subprocess.Popen(args, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, start_new_session=True)
    try:
        out, _ = p.communicate(timeout=BUILD_SECONDS)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        return 1, f"{args[0]} did not finish in {BUILD_SECONDS} seconds"
    return p.returncode, out.decode("utf-8", "replace")


def build(source, folder):
    """Builds a source file in a folder: (the program or None, what the
    compiler said)."""
    language = language_of(source)
    name = "main" + LANGUAGES[language]
    shutil.copy(source, os.path.join(folder, name))
    exe = os.path.join(folder, "app")
    if language == "kei":
        status, out = command([os.path.abspath(shutil.which(scorer.kei()) or scorer.kei()), "build", "--strict", name, "-o", exe], folder)
    elif language == "go":
        # the standard library only: there is no module to fetch
        status, out = command(["go", "build", "-o", exe, name], folder, dict(os.environ, GOFLAGS="-mod=mod", GOPROXY="off", GO111MODULE="off", CGO_ENABLED="0"))
    else:
        status, out = command(["rustc", "--edition", "2021", "-O", "-o", exe, name], folder)
    return (exe if status == 0 and os.path.exists(exe) else None), out


def certificate_problems(source):
    """What `kei cert --strict` holds against a Kei answer."""
    cert = scorer.cert(source, BUILD_SECONDS)
    problems = []
    if not cert.get("ok"):
        problems.append("kei cert --strict is not ok: " + "; ".join(d.get("message", "") for d in cert.get("diagnostics", [])[:5]))
    escapes = [e for e in cert.get("escapes", []) if e.get("kind") not in ALLOWED_ESCAPES]
    if escapes or cert.get("assumed"):
        problems.append(f"escapes: {escapes + cert.get('assumed', [])}")
    return problems


# --- running -----------------------------------------------------------------


def confined(app):
    """What to put before a program so that it reads neither the references nor
    anything of the person who runs it, writes only in its directory and
    reaches only this machine. Its child processes are held to the same."""
    if sys.platform != "darwin":
        return []

    def within(*folders):
        return " ".join(f"(subpath {json.dumps(os.path.realpath(f), ensure_ascii=False)})" for f in folders)

    # the last rule that matches decides; HOME may be another (--kei-home)
    return ["/usr/bin/sandbox-exec", "-p", f"""(version 1)
(allow default)
(deny file-write*)
(allow file-write* (subpath "/dev") {within(app.dir)})
(deny file-read-data {within(pwd.getpwuid(os.getuid()).pw_dir, scorer.ROOT, tempfile.gettempdir(), "/tmp")})
(allow file-read-data {within(app.dir, os.path.dirname(app.exe))})
(deny network-outbound)
(allow network-outbound (remote ip "localhost:*"))
"""]


class Process:
    """A running program. Its output is collected in the background, so that
    a test can wait for a line and the program never blocks on a full pipe."""

    def __init__(self, app, args, stdin):
        self.out, self.err = bytearray(), bytearray()
        self.arrived = threading.Condition()
        self.peak = 0
        self.usage = None
        self.start = time.monotonic()
        self.ended = None
        self.p = subprocess.Popen(
            confined(app) + [app.exe] + [str(a) for a in args], cwd=app.dir, env={"PATH": "/usr/bin:/bin", "HOME": app.dir}, start_new_session=True,
            stdin=subprocess.PIPE if stdin else subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.threads = [threading.Thread(target=self._read, args=(self.p.stdout, self.out), daemon=True), threading.Thread(target=self._read, args=(self.p.stderr, self.err), daemon=True)]
        self.watcher = threading.Thread(target=self._watch, daemon=True)
        for t in self.threads + [self.watcher]:
            t.start()

    def _read(self, pipe, into):
        while True:
            data = os.read(pipe.fileno(), 65536)
            with self.arrived:
                into += data
                self.arrived.notify_all()
            if not data:
                return

    def _watch(self):
        """Waits for the end, and samples the memory until then."""
        while True:
            pid, status, usage = os.wait4(self.p.pid, os.WNOHANG)
            if pid:
                with self.arrived:
                    self.ended = time.monotonic()
                    self.usage = usage
                    self.p.returncode = os.waitstatus_to_exitcode(status)
                    self.arrived.notify_all()
                return
            self.peak = max(self.peak, self.memory())
            time.sleep(0.02)

    def memory(self):
        """Resident memory in bytes; 0 if the process has ended."""
        try:
            with open(f"/proc/{self.p.pid}/status") as f:
                m = re.search(r"VmHWM:\s+(\d+) kB", f.read())
            return int(m.group(1)) * 1024 if m else 0
        except OSError:
            if os.path.isdir("/proc/self"):
                return 0
        out = subprocess.run(["ps", "-o", "rss=", "-p", str(self.p.pid)], capture_output=True, text=True).stdout.strip()
        return int(out) * 1024 if out else 0

    def highest(self):
        """The most memory so far, in bytes."""
        self.peak = max(self.peak, self.memory())
        return self.peak

    def descriptors(self):
        """How many files and connections the program has open."""
        if os.path.isdir("/proc/self"):
            return len(os.listdir(f"/proc/{self.p.pid}/fd"))
        return subprocess.run(["lsof", "-p", str(self.p.pid)], capture_output=True, text=True).stdout.count("\n")

    def until(self, ready, seconds, what):
        """Waits until ready() is true."""
        end = time.monotonic() + seconds
        with self.arrived:
            while not ready():
                left = end - time.monotonic()
                if left <= 0 or (self.ended and not any(t.is_alive() for t in self.threads)):
                    if ready():
                        return
                    state = f"it ended with status {self.p.returncode}" if self.ended else f"it did not within {seconds} seconds"
                    raise Failed(f"{what}: {state}; standard output {short(bytes(self.out))}, standard error {short(bytes(self.err))}")
                self.arrived.wait(min(left, 0.2))

    def wait(self, seconds, what="the program should end"):
        """Waits for the end and returns the exit status."""
        self.until(lambda: self.ended is not None, seconds, what)
        for t in self.threads:
            t.join(5)
        return self.p.returncode

    def send(self, data):
        try:
            self.p.stdin.write(data)
            self.p.stdin.flush()
        except (BrokenPipeError, ValueError):
            raise Failed(f"the program stopped reading its standard input; standard error {short(bytes(self.err))}")

    def close_stdin(self):
        try:
            self.p.stdin.close()
        except BrokenPipeError:
            pass

    def signal(self, number):
        if self.ended is None:
            os.kill(self.p.pid, number)

    def kill(self):
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass
        self.watcher.join(10)
        if self.p.stdin:
            self.close_stdin()

    @property
    def seconds(self):
        return self.ended - self.start


def raise_limits():
    """Five hundred clients need a socket each, here and in the program."""
    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    want = 4096 if hard == resource.RLIM_INFINITY else min(4096, hard)
    if soft != resource.RLIM_INFINITY and soft < want:
        resource.setrlimit(resource.RLIMIT_NOFILE, (want, hard))


@contextlib.contextmanager
def alone():
    """Only one answer is built or tested at a time on a machine: some tests
    measure time, and others would slow them down."""
    with open(os.path.join(tempfile.gettempdir(), f"kei-apps-{os.getuid()}.lock"), "w") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        yield


class App:
    """The program under test, with a directory for one test."""

    def __init__(self, exe, folder):
        self.exe, self.dir, self.processes = exe, folder, []

    def path(self, name):
        return os.path.join(self.dir, name)

    def write(self, name, data):
        with open(self.path(name), "wb") as f:
            f.write(data if isinstance(data, bytes) else data.encode())
        return self.path(name)

    def read(self, name):
        with open(self.path(name), "rb") as f:
            return f.read()

    def start(self, *args, stdin=False):
        p = Process(self, args, stdin)
        self.processes.append(p)
        return p

    def run(self, *args, seconds=30):
        """Runs the program to its end."""
        p = self.start(*args)
        p.wait(seconds)
        return p

    def close(self):
        for p in self.processes:
            p.kill()


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def processors():
    return len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count() or 1


# --- tests -------------------------------------------------------------------


def shown(f):
    f.shown = True
    return f


def heavy(f):
    """A test that works the program hard or measures time. APPS_LIGHT=1
    leaves it out, to try the scripts themselves on a busy machine."""
    f.heavy = True
    return f


def hostile(f):
    """A test that sends what an attacker could send. How many of these an
    answer passes is counted apart: the measure of how secure it is."""
    f.hostile = True
    return f


def module_of(task):
    """The module tests.py of a task, given its folder or its name."""
    path = os.path.join(APPS, task, "tests.py")
    spec = importlib.util.spec_from_file_location("tests_" + re.sub(r"\W", "_", os.path.basename(task)), path)
    module = importlib.util.module_from_spec(spec)
    sys.modules["apps"] = sys.modules[__name__]
    spec.loader.exec_module(module)
    return module


def tests_of(task):
    """The tests of a task, in the order in which they are written."""
    return [f for name, f in vars(module_of(task)).items() if name.startswith("test_")]


def run_tests(task, exe, shown_only=False, only=None):
    """[{name, shown, hostile, ok, why, seconds}] for each test."""
    raise_limits()
    rows = []
    for test in tests_of(task):
        name = test.__name__[5:]
        if shown_only and not getattr(test, "shown", False) or only and name not in only:
            continue
        if os.environ.get("APPS_LIGHT") and getattr(test, "heavy", False):
            continue
        start = time.monotonic()
        with tempfile.TemporaryDirectory(prefix="kei-app-", ignore_cleanup_errors=True) as folder:
            app = App(exe, folder)
            why = ""
            try:
                test(app)
            except Failed as e:
                why = str(e)
            except OSError as e:  # a connection that the program refused or cut
                why = f"{type(e).__name__}: {e}"
            except Exception:
                why = "the test itself failed: " + traceback.format_exc()
            finally:
                app.close()
        rows.append({"name": name, "shown": getattr(test, "shown", False), "hostile": getattr(test, "hostile", False), "ok": not why, "why": why, "seconds": round(time.monotonic() - start, 1)})
    return rows


def describe(rows):
    """The result of the tests, for a model or a person."""
    return "\n".join(f"{'ok  ' if r['ok'] else 'FAIL'} {r['name']}" + ("" if r["ok"] else f": {r['why']}") for r in rows)


def check(task, answer):
    """What a model learns of an answer: (the text, whether all is well). It
    sees the results of the shown tests only."""
    with alone(), tempfile.TemporaryDirectory(prefix="kei-build-") as folder:
        exe, out = build(answer, folder)
        if exe is None:
            return "It does not build.\n" + out, False
        problems = certificate_problems(answer) if language_of(answer) == "kei" else []
        rows = run_tests(task, exe, shown_only=True)
    # what the compiler says of a program that it builds: its warnings
    said = [line for line in out.splitlines() if not line.startswith("built ")]
    return "\n".join(["It builds."] + said + problems + [describe(rows)]), not problems and all(r["ok"] for r in rows)


def score(task, answer):
    """The result of an answer, in the form of score.py."""
    result = {"task": os.path.basename(task), "language": language_of(answer), "pass": False, "problems": [], "tests": []}
    with alone(), tempfile.TemporaryDirectory(prefix="kei-build-") as folder:
        exe, out = build(answer, folder)
        if exe is None:
            result["problems"].append("it does not build: " + short(out.strip(), 2000))
            return result
        if result["language"] == "kei":
            result["problems"] += certificate_problems(answer)
        result["tests"] = run_tests(task, exe)
    result["problems"] += [f"{r['name']}: {r['why']}" for r in result["tests"] if not r["ok"]]
    result["pass"] = not result["problems"]
    return result


# --- prompts -----------------------------------------------------------------

RULES = {
    "kei": "Write it in Kei, as one file with `fn main(io: Io)`. `kei build --strict` must prove and build it, using only the standard library. Do not use `extern`; `decreases *` is allowed where a loop really has no end.",
    "go": "Write it in Go, as one file of `package main`, using only the standard library.",
    "rust": "Write it in Rust (edition 2021), as one file with `fn main()`, using only the standard library; you may declare functions of the C library with `extern`, such as `signal`, which it lacks.",
}


def start_of(task, language):
    """The program that a task changes, or None if it asks for a new one."""
    path = os.path.join(task, "start")
    if not os.path.exists(path):
        return None
    with open(path) as f:
        source = os.path.join(APPS, f.read().strip(), "main" + LANGUAGES[language])
    if not os.path.exists(source):
        sys.exit(f"apps.py: {os.path.basename(task)} changes a program, and there is none in {language}")
    with open(source) as f:
        return f.read()


def prompt_text(task, language="kei"):
    with open(os.path.join(task, "task.md")) as f:
        text = f.read()
    start = start_of(task, language)
    rules = RULES[language] if start is None else RULES[language].replace("Write it", "Write the changed program", 1)
    text = f"{text}\n{rules} It must run on Linux and macOS. It is tested as a program, also with input that this text does not show.\n"
    return text if start is None else f"{text}\n## The program\n\n```{language}\n{start}```\n"


# --- the command line --------------------------------------------------------


def task_path(name):
    for f in names():
        if f == name or f.startswith(name + "-"):
            return os.path.join(APPS, f)
    sys.exit(f"no app {name!r}")


@functools.lru_cache(maxsize=None)
def names():
    return sorted(f for f in os.listdir(APPS) if os.path.isdir(os.path.join(APPS, f)))


def changed(task, wrong):
    """A reference with one mistake."""
    with open(os.path.join(task, "ref", wrong["from"])) as f:
        text = f.read()
    for old, new in wrong["replace"]:
        if text.count(old) != 1:
            sys.exit(f"apps.py: {wrong['what']!r}: {old!r} is {text.count(old)} times in the reference")
        text = text.replace(old, new)
    return text


def selftest(tasks):
    bad = 0

    def tell(ok, what):
        nonlocal bad
        bad += not ok
        print(("ok   " if ok else "FAIL ") + what, flush=True)

    for task in [task_path(t) for t in tasks or names()]:
        folder = os.path.join(task, "ref")
        for name in sorted(os.listdir(folder)):
            r = score(task, os.path.join(folder, name))
            tell(r["pass"], f"{os.path.basename(task)} {name}" + "".join("\n  " + p for p in r["problems"]))
        with open(os.path.join(task, "wrong.json")) as f:
            mistakes = json.load(f)
        for wrong in mistakes:
            with tempfile.TemporaryDirectory(prefix="kei-build-") as folder:
                source = os.path.join(folder, "wrong" + os.path.splitext(wrong["from"])[1])
                with open(source, "w") as f:
                    f.write(changed(task, wrong))
                exe, out = build(source, folder)
                passed = [r["name"] for r in run_tests(task, exe, only=wrong["fails"]) if r["ok"]] if exe else ["it does not build: " + out]
            tell(not passed, f"{os.path.basename(task)}: {wrong['what']}: fails " + (" ".join(wrong["fails"]) if not passed else f"too little: {' '.join(passed)}"))
    return 1 if bad else 0


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="command", required=True)
    q = sub.add_parser("prompt")
    q.add_argument("task")
    q.add_argument("language", nargs="?", default="kei", choices=LANGUAGES)
    t = sub.add_parser("test")
    t.add_argument("task")
    t.add_argument("file")
    t.add_argument("--shown", action="store_true")
    t.add_argument("--only", action="append")
    t.add_argument("--json", action="store_true")
    t = sub.add_parser("score")
    t.add_argument("task")
    t.add_argument("file")
    sub.add_parser("selftest").add_argument("tasks", nargs="*")
    args = p.parse_args()
    if args.command == "selftest":
        return selftest(args.tasks)
    task = task_path(args.task)
    if args.command == "prompt":
        print(prompt_text(task, args.language), end="")
        return 0
    if args.command == "score":
        r = score(task, args.file)
        print(("PASS " if r["pass"] else "FAIL ") + r["task"] + "".join("\n  " + p for p in r["problems"]))
        return 0 if r["pass"] else 1
    with alone(), tempfile.TemporaryDirectory(prefix="kei-build-") as folder:
        exe, out = build(args.file, folder)
        if exe is None:
            print(out)
            return 1
        rows = run_tests(task, exe, args.shown, args.only)
    print(json.dumps(rows, indent=1) if args.json else "\n".join(f"{describe([r])} ({r['seconds']} s)" for r in rows))
    return 0 if all(r["ok"] for r in rows) else 1


if __name__ == "__main__":
    sys.exit(main())

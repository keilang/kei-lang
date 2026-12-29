# AI benchmark (vericoding)

Tasks in which a model gets only the contract of a function and has to write
the body and its proof. The fifty in `tasks/` cover arrays, strings, structs
and enums, recursion over numbers and recursive data, the standard library
with function values, structured concurrency and fixed-width integers. The
thirty-two in `hard/` need longer proofs, such as stable matching, shortest
paths, inserting into a balanced tree and the tower of Hanoi. In a third set,
`upkeep/`, a model [changes a file that works](#changing-a-file-that-works),
and in a fourth, `apps/`, it [writes a whole program](#writing-a-whole-program).

Each file is a reference solution that `kei verify --strict` proves and
`kei test --strict` passes. `score.py` turns it into a prompt and scores
answers:

```bash
sh tools/bootstrap.sh                           # target/kei
bench/ai/score.py list                          # the task names
bench/ai/score.py prompt 19-parse-nat           # the prompt for one task
bench/ai/score.py prompt 19 --with-spec         # with `kei spec` in front
bench/ai/score.py score 19 answer.kei           # PASS or FAIL with reasons
bench/ai/score.py selftest                      # every reference in tasks/ passes
bench/ai/score.py selftest bench/ai/hard/*.kei  # and in hard/ (a minute)
```

The prompt keeps the comments, imports, types, `spec fn`s, contract-free
public functions (they are definitions the contracts use) and the signature
and contract of every other `pub fn`. It drops their bodies, private helpers
and `lemma fn`s, which belong to the reference proof, and everything after
the line `// The rest belongs to the reference proof: a prompt leaves it out.`

An answer passes only if all of these hold:

- `kei cert --strict` on it reports `ok`.
- Every public function the task asks for exists, with the same signature,
  `requires` and `ensures`, and reaches the reference's level (normally
  `proved+tested`). Adding a `decreases` clause is allowed, since a recursive
  body needs one.
- Every given `spec fn`, type and contract-free public function is unchanged.
- Nothing is assumed or trusted: no escapes and no `extern`.

So an answer cannot pass by weakening a contract, changing a definition
that a contract uses, or skipping the proof. `tests/cases/bench_ai.json` checks that
every reference in `tasks/` passes and that answers which change the task
fail. CI does not prove `hard/`, which would add most of a minute to it, so
run that selftest after a change to the prover.

## Changing a file that works

The thirteen tasks in `upkeep/` start from a proved file. Its first comment
asks for a change: fix behaviour that the contracts leave open, make a
contract stronger, add a feature or split a long function. The reference in
`upkeep/after/` is the same file after the change, followed by code that
checks an answer and that no prompt shows.

```bash
bench/ai/score.py prompt 02-transfer
bench/ai/score.py score 02-transfer answer.kei
bench/ai/score.py selftest bench/ai/upkeep/*.kei   # 40 seconds
```

A contract may change here, so it is not compared as text. The scorer adds a
function with the old contract for each public function, which only calls it,
and proves that. An answer passes if

- `kei cert --strict` on it reports `ok`, without escapes or `extern`,
- every public function still promises what it did, and asks no more of its
  callers,
- the new contracts are strong enough to prove what the task asks for,
- the program of the checks prints what it prints with the reference,
- types, `spec fn`s and functions that contracts use are unchanged, unless the
  task asks for it.

`report` also counts the answers that weakened a contract and those that
`kei review` would ask a person to read. CI scores two of these tasks. The
design is in [ADR 0146](../../docs/adr/0146-ai-benchmark-for-upkeep.md)
(Japanese).

## Writing a whole program

The tasks in `apps/` describe a program and what it must withstand:

| Task | Program |
|---|---|
| `01-bank` | a TCP server that moves money between accounts for 500 clients at once |
| `02-fetch` | a bulk downloader with a limit, timeouts, retries and cancellation |
| `03-kv` | a key-value store in one file that survives `kill -9` |
| `04-ray` | a ray tracer that writes PNG files and uses all processors |
| `05-bill` | invoices, shares and compound interest, exact to the last unit |
| `06-market` | a stock market with fees and nested transactions that can be undone |
| `07-market-change` | the program of `06-market`, given with the prompt: orders that end, change and keep their own fee |
| `08-share` | a file server on HTTP that anyone can reach: hostile paths, links, requests and clients |

`06-market` and `07-market-change` are made so that a program can pass the shown tests and still be
wrong: an amount that overflows only for large orders, a copy that shares its
lists with the original, a place in line that a change must keep.

Tests marked `@hostile` send what an attacker could send: a path that leads
out of the directory, a head without an end, a length that lies. `report`
counts them apart, as the measure of how secure the answers are ([ADR 0208](../../docs/adr/0208-hostile-input-in-the-benchmark.md),
Japanese).

The text (`task.md`) names no language, so the same task can be given in Kei,
Go and Rust: a task that fails only in Kei shows what Kei lacks. An answer is
one source file that uses only the standard library. It passes if it builds
and passes every test in `tests.py`, which runs the program from outside. A
model sees the results of the few tests marked `@shown` while it works. A Kei
answer must also be accepted by `kei cert --strict` without escapes, except
`decreases *`, which a server needs.

```bash
bench/ai/apps.py prompt 01-bank go              # the prompt in one language
bench/ai/apps.py score 01-bank answer.kei       # PASS or FAIL with reasons
bench/ai/apps.py test 01-bank answer.kei --only stop   # one test
bench/ai/apps.py selftest                       # several minutes
```

`selftest` checks the tests as well: the references in `ref/` pass, and each
mistake in `wrong.json`, made in a reference, fails the tests it names. A task
that changes a program names the folder of that program in `start`. Run it
after a change to a task and, with a quiet machine, before a measurement. It
needs Go and Rust; CI runs only the Kei reference of `03-kv`, without the
tests marked `@heavy` (`APPS_LIGHT=1`), which fail on a busy machine.

The answers of a model run as programs, and `check` lets a model run any
program it likes, a shell too. On macOS they run in a sandbox: they read
neither the references nor your files, write only in the directory of the
test and reach only the machine itself. On Linux there is no sandbox yet, so
use a machine or a container that holds nothing else. The design is in [ADR 0188](../../docs/adr/0188-ai-benchmark-for-whole-programs.md)
(Japanese).

## Running models

`run.py` gives tasks to models through the Claude Code CLI, which must be
signed in. A model gets the prompt, `kei spec` and one tool, `check`, which
proves and tests a complete file a limited number of times. It has no shell
and no files, so it cannot look at a reference; what its programs in `apps/`
can reach is [above](#writing-a-whole-program).

```bash
bench/ai/run.py run OUT --models claude-opus-5-5,claude-opus-5-6
bench/ai/run.py run OUT --models claude-opus-5-5,claude-opus-5-6 \
    --dir hard --checks 10 --reps 3 --effort max
bench/ai/run.py report OUT                      # tables, as Markdown
bench/ai/run.py errors OUT                      # what the failed checks said
```

Compare models only within one `run`: they then take turns on the same tasks
under the same load. Repeat before you trust a small gap (`--reps`; `report`
says how often two equally good models would differ as much). Some answers in
`hard/` keep Z3 busy for minutes, so use few `--jobs` there. For
`apps/`, name the languages, as in `--dir apps --languages kei,go,rust
--checks 12`; the answers are built and tested one at a time. An interrupted
`run` goes on where it stopped when you give the same command again.

## Measuring a release

Each release adds its lines to the table in [`results/`](results/), with the
kei of the release and the newest Opus model at effort `medium`:

```bash
export KEI=$HOME/.local/bin/kei                 # the release, installed
M=claude-opus-5-6
bench/ai/run.py run OUT --models $M
bench/ai/run.py run OUT --models $M --dir hard --checks 10 --jobs 2
bench/ai/run.py run OUT --models $M --dir upkeep --checks 10
bench/ai/run.py errors OUT                      # what they tripped over
bench/ai/run.py rows OUT > bench/ai/results/$(date +%F)-v1.0.0.tsv
bench/ai/run.py history --write                 # the table
```

When the model is a new one, measure the release before with it too.
Otherwise nobody can tell whether the language or the model changed the
numbers.

Results are in [`results/`](results/). The design is in
[ADR 0041](../../docs/adr/0041-vericoding-benchmark.md) (Japanese).

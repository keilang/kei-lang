# Package `std/os`

std/os: files, standard streams, command-line arguments and exit codes.
Every function needs a capability (`Fs`, `Console`, `Env` or `Proc`, all of
which `Io` can be passed for), so effects show in signatures (ADR 0029).
These functions are implemented by the Kei runtime; their contracts are
part of the trusted base listed by `kei cert`.

## Contents

- [`ReadResult`](#readresult)
- [`DirResult`](#dirresult)
- [`Status`](#status)
- [`Output`](#output)
- [`LineResult`](#lineresult)
- [`BytesResult`](#bytesresult)
- [`Child`](#child)
- [`Reply`](#reply)
- [`read_file`](#read_file)
- [`write_file`](#write_file)
- [`read_stdin`](#read_stdin)
- [`print`](#print)
- [`eprint`](#eprint)
- [`flush`](#flush)
- [`self_path`](#self_path)
- [`args`](#args)
- [`exit`](#exit)
- [`list_dir`](#list_dir)
- [`real_path`](#real_path)
- [`run`](#run)
- [`run_io`](#run_io)
- [`read_line`](#read_line)
- [`read_bytes`](#read_bytes)
- [`no_child`](#no_child)
- [`started`](#started)
- [`start`](#start)
- [`exchange`](#exchange)
- [`stop`](#stop)
- [`environ`](#environ)
- [`env`](#env)

## Types

### `ReadResult`

```kei
pub enum ReadResult {
    Content(Str),
    ReadError(Str),
}
```

The outcome of reading a file.

### `DirResult`

```kei
pub enum DirResult {
    Entries([Str]),
    DirError(Str),
}
```

The entries of a directory.

### `Status`

```kei
pub type Status = Int where -1 <= self && self <= 255
```

An exit status, or -1 if the program could not be run or was killed.

### `Output`

```kei
pub struct Output {
    status: Status,
    out: Str,
}
```

What a program run by `run_io` wrote to standard output, and its exit
status.

### `LineResult`

```kei
pub enum LineResult {
    Line(Str),
    EndOfInput,
}
```

A line of standard input, or the end of it.

### `BytesResult`

```kei
pub enum BytesResult {
    Bytes(Str),
    InputEnded(Str),
}
```

What `read_bytes` read: all the bytes asked for, or, if standard input
ended first, the bytes that were left.

### `Child`

```kei
pub opaque struct Child { .. }
```

A program started by `start`, running alongside this one. Only the
thread that started it can talk to it.

### `Reply`

```kei
pub enum Reply {
    Answer(Str),
    Ended(Str),
}
```

What a child wrote in reply to `exchange`: its output up to the line that
ends the answer (`Answer`), or, if it ended its output before that line,
all it wrote (`Ended`).

## Functions

### `read_file`

```kei
pub extern fn read_file(fs: Fs, path: Str) -> ReadResult
```

Reads a whole file. Errors carry the operating system's message.

### `write_file`

```kei
pub extern fn write_file(fs: Fs, path: Str, data: Str) -> Bool
```

Writes (creates or truncates) a file. Returns false on failure.

### `read_stdin`

```kei
pub extern fn read_stdin(con: Console) -> Str
```

Reads all of standard input.

### `print`

```kei
pub extern fn print(con: Console, s: Str)
```

Writes to standard output / standard error without a newline.

### `eprint`

```kei
pub extern fn eprint(con: Console, s: Str)
```

### `flush`

```kei
pub extern fn flush(con: Console)
```

Writes out what standard output holds. Output is buffered and written
when the buffer fills, before the program reads standard input, runs
another program or ends; a program that answers on standard output while
another of its tasks waits on standard input flushes after each answer.

### `self_path`

```kei
pub extern fn self_path(vars: Env) -> Str
```

The absolute path of the running program's executable, with symbolic
links resolved, or "" where the system cannot tell. A program that runs
itself again, or finds files installed beside it, starts from this path
rather than from a name looked up on the PATH, which may name another
program.

### `args`

```kei
pub extern fn args(vars: Env) -> [Str]
```

Command-line arguments after the program name.

### `exit`

```kei
pub extern fn exit(proc: Proc, code: Int) -> Never
    requires 0 <= code && code <= 255
```

Ends the program with an exit status.

### `list_dir`

```kei
pub extern fn list_dir(fs: Fs, path: Str) -> DirResult
```

Lists a directory, sorted by name, without `.` and `..`; names of
subdirectories end with `/`.

### `real_path`

```kei
pub extern fn real_path(fs: Fs, path: Str) -> Str
```

The absolute form of a path with symbolic links resolved, or "" if it
does not exist.

### `run`

```kei
pub extern fn run(proc: Proc, argv: [Str]) -> Int
    ensures -1 <= result && result <= 255
```

Runs a program (searched in PATH) with arguments and waits for it. The
result is its exit status, or -1 if it could not be run or was killed. No
program can be given an argument with a NUL byte in it: that gives -1 too.

### `run_io`

```kei
pub fn run_io(proc: Proc, argv: [Str], input: Str) -> Output
```

Runs a program (searched in PATH) with arguments, gives it `input` on
standard input, and waits for it. Its standard error is inherited from
the current process.

### `read_line`

```kei
pub fn read_line(con: Console) -> LineResult
```

Reads one line of standard input, without its line break. Standard
output is flushed first, so a program that answers requests line by line
shows each answer before it waits for the next request.

### `read_bytes`

```kei
pub fn read_bytes(con: Console, n: Int) -> BytesResult
    requires 0 <= n
```

Reads exactly n bytes of standard input, as a protocol that announces the
length of a message before it (such as `Content-Length:`) needs. It reads
from the same buffer as `read_line`, so a header line and the body after
it can be read in turn. Standard output is flushed first.

### `no_child`

```kei
pub fn no_child() -> Child
```

No program, to hold the place of one until it is started.

### `started`

```kei
pub fn started(c: Child) -> Bool
```

Whether `start` could start it.

### `start`

```kei
pub fn start(proc: Proc, argv: [Str]) -> Child
```

Starts a program (searched in PATH) with arguments, its standard input
and output connected to this program and its standard error inherited.
`started` says whether it could be.

### `exchange`

```kei
pub fn exchange(proc: Proc, c: Child, input: Str, until: Str) -> Reply
```

Writes `input` to the child's standard input and reads its standard
output up to the first line equal to `until`, which is not part of the
answer. Output after that line is kept for the next exchange. All of
`input` is written, unless the child stops reading it.

### `stop`

```kei
pub fn stop(proc: Proc, c: Child) -> Status
```

Closes the child's standard input and waits for it to end.

### `environ`

```kei
pub extern fn environ(vars: Env) -> [Str]
```

Every environment variable, each as `NAME=value`, in the order the system
gives them.

### `env`

```kei
pub extern fn env(vars: Env, name: Str) -> Str
```

The value of an environment variable, or "" if it is not set.

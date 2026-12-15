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
- [`read_file`](#read_file)
- [`write_file`](#write_file)
- [`read_stdin`](#read_stdin)
- [`print`](#print)
- [`eprint`](#eprint)
- [`args`](#args)
- [`exit`](#exit)
- [`list_dir`](#list_dir)
- [`real_path`](#real_path)
- [`run`](#run)
- [`run_io`](#run_io)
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

### `args`

```kei
pub extern fn args(vars: Env) -> [Str]
```

Command-line arguments after the program name.

### `exit`

```kei
pub extern fn exit(proc: Proc, code: Int)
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
result is its exit status, or -1 if it could not be run or was killed.

### `run_io`

```kei
pub fn run_io(proc: Proc, argv: [Str], input: Str) -> Output
```

Runs a program (searched in PATH) with arguments, gives it `input` on
standard input, and waits for it. Its standard error is inherited from
the current process.

### `env`

```kei
pub extern fn env(vars: Env, name: Str) -> Str
```

The value of an environment variable, or "" if it is not set.

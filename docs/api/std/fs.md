# Package `std/fs`

std/fs: files and directories. Every operation needs the `Fs` capability
and returns a `Result`, and every failure is an `Error` value that says
which operation failed, on which path, why (as an `ErrorKind` a program can
match on) and the operating system's message.

Paths containing a NUL byte are rejected before they reach the operating
system, so "a\0b" can never silently mean "a". There is deliberately no
recursive delete: removing a tree is written out with `list` and `remove`.

## Contents

- [`ErrorKind`](#errorkind)
- [`Error`](#error)
- [`FileKind`](#filekind)
- [`Info`](#info)
- [`valid`](#valid)
- [`read`](#read)
- [`write`](#write)
- [`append`](#append)
- [`stat`](#stat)
- [`is_file`](#is_file)
- [`is_dir`](#is_dir)
- [`mkdir`](#mkdir)
- [`mkdir_all`](#mkdir_all)
- [`remove`](#remove)
- [`rename`](#rename)
- [`list`](#list)
- [`describe`](#describe)

## Types

### `ErrorKind`

```kei
pub enum ErrorKind {
    NotFound,
    Exists,
    Denied,
    NotDir,
    IsDir,
    NotEmpty,
    Invalid,
    Other,
}
```

Why an operation failed.

### `Error`

```kei
pub struct Error {
    op: Str,
    path: Str,
    kind: ErrorKind,
    message: Str,
}
```

### `FileKind`

```kei
pub enum FileKind {
    File,
    Dir,
    Special,
}
```

What a path names (symbolic links are followed).

### `Info`

```kei
pub struct Info {
    kind: FileKind,
    size: Int,
    // permission bits, such as 0o644 (420)
    mode: Int,
    // last modification, in seconds since 1970-01-01T00:00:00Z
    mtime: Int,
}
```

## Functions

### `valid`

```kei
pub fn valid(p: Str) -> Bool
    ensures result ==> len(p) > 0 && (forall k in 0..len(p): p[k] != 0)
```

p can be passed to the operating system: not empty and without NUL.

### `read`

```kei
pub fn read(fs: Fs, p: Str) -> Result<Str, Error>
```

The whole contents of a file.

### `write`

```kei
pub fn write(fs: Fs, p: Str, data: Str) -> Result<Int, Error>
```

Creates or truncates a file and writes data to it; the result is the
number of bytes written.

### `append`

```kei
pub fn append(fs: Fs, p: Str, data: Str) -> Result<Int, Error>
```

Appends data to a file, creating it if needed; the result is the number of
bytes written.

### `stat`

```kei
pub fn stat(fs: Fs, p: Str) -> Result<Info, Error>
```

What p names, following symbolic links.

### `is_file`

```kei
pub fn is_file(fs: Fs, p: Str) -> Bool
```

p names an existing regular file.

### `is_dir`

```kei
pub fn is_dir(fs: Fs, p: Str) -> Bool
```

p names an existing directory.

### `mkdir`

```kei
pub fn mkdir(fs: Fs, p: Str) -> Result<Str, Error>
```

Creates the directory p; its parent must exist. The result is p.

### `mkdir_all`

```kei
pub fn mkdir_all(fs: Fs, p: Str) -> Result<Str, Error>
```

Creates the directory p and any missing parents. An existing directory is
not an error; an existing file in the way is. The result is p cleaned.

### `remove`

```kei
pub fn remove(fs: Fs, p: Str) -> Result<Str, Error>
```

Removes a file or an empty directory. The result is p.

### `rename`

```kei
pub fn rename(fs: Fs, from: Str, to: Str) -> Result<Str, Error>
```

Renames (moves) a file or directory, replacing `to` if it is a file on
systems that allow it. The result is `to`.

### `list`

```kei
pub fn list(fs: Fs, p: Str) -> Result<[Str], Error>
```

The entries of a directory, sorted by name, without `.` and `..`; names
of subdirectories end with `/`.

### `describe`

```kei
pub fn describe(e: Error) -> Str {
    return e.op + " " + e.path + ": " + e.message
}
```

A one-line description of an error, such as
`remove /tmp/x: Directory not empty`.

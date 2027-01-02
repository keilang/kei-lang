# Package `std/fs`

std/fs: files and directories. Every operation needs the `Fs` capability
and returns a `Result`, and every failure is an `Error` value that says
which operation failed, on which path, why (as an `ErrorKind` a program can
match on) and the operating system's message.

Paths containing a NUL byte are rejected before they reach the operating
system, so "a\0b" can never silently mean "a". There is deliberately no
recursive delete: removing a tree is written out with `list` and `remove`.

A name that comes from somebody else, such as a client, is only safe with the
functions whose names end in `_beneath`: it cannot lead out of a directory.

## Contents

- [`ErrorKind`](#errorkind)
- [`Error`](#error)
- [`FileKind`](#filekind)
- [`Info`](#info)
- [`File`](#file)
- [`Lines`](#lines)
- [`Reader`](#reader)
- [`valid`](#valid)
- [`read`](#read)
- [`read_at`](#read_at)
- [`open`](#open)
- [`read_open`](#read_open)
- [`stat_open`](#stat_open)
- [`close`](#close)
- [`lines`](#lines-1)
- [`next_line`](#next_line)
- [`reader`](#reader-1)
- [`offset`](#offset)
- [`next`](#next)
- [`write`](#write)
- [`append`](#append)
- [`stat`](#stat)
- [`is_file`](#is_file)
- [`is_dir`](#is_dir)
- [`mkdir`](#mkdir)
- [`mkdir_all`](#mkdir_all)
- [`remove`](#remove)
- [`rename`](#rename)
- [`truncate`](#truncate)
- [`sync`](#sync)
- [`list`](#list)
- [`read_beneath`](#read_beneath)
- [`open_beneath`](#open_beneath)
- [`write_beneath`](#write_beneath)
- [`append_beneath`](#append_beneath)
- [`stat_beneath`](#stat_beneath)
- [`list_beneath`](#list_beneath)
- [`mkdir_all_beneath`](#mkdir_all_beneath)
- [`remove_beneath`](#remove_beneath)
- [`rename_beneath`](#rename_beneath)
- [`sync_beneath`](#sync_beneath)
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

What a path names. Symbolic links are followed; `stat_beneath` does not follow
them, and calls them `Special`.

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

### `File`

```kei
pub opaque struct File { .. }
```

An open file. It stays the same file, whole, when another one takes its name
while it is read, which the functions that take a path cannot promise. Until
`close` it takes one of the open files that the system allows a program.

### `Lines`

```kei
pub opaque struct Lines { .. }
```

A file that is read line by line, and how far. Nothing stays open between
two lines, so there is nothing to close.

### `Reader`

```kei
pub opaque struct Reader { .. }
```

A file that is read in pieces from one end to the other, and how far.
Nothing stays open between two pieces, so there is nothing to close.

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

### `read_at`

```kei
pub fn read_at(fs: Fs, p: Str, at: Int, n: Int) -> Result<Str, Error>
    requires 0 <= at && 1 <= n && n <= 1073741824
    ensures match result { Ok(s) => len(s) <= n, Err(_) => true }
```

Up to n bytes of a file from the offset at, "" at its end. A pipe or a
terminal has no offsets, so it is an error: `read` and `next_line` read one.

### `open`

```kei
pub fn open(fs: Fs, p: Str) -> Result<File, Error>
```

Opens a file for reading. Everything else, such as a directory or a pipe, is
an error.

    let f = fs.open(io, "movie.mp4")?
    let part = fs.read_open(io, f, 0, 65536)
    fs.close(io, f)

### `read_open`

```kei
pub fn read_open(fs: Fs, f: File, at: Int, n: Int) -> Result<Str, Error>
    requires 0 <= at && 1 <= n && n <= 1073741824
    ensures match result { Ok(s) => len(s) <= n, Err(_) => true }
```

Up to n bytes of an open file from the offset at; fewer, or "", only where
the file ends.

### `stat_open`

```kei
pub fn stat_open(fs: Fs, f: File) -> Result<Info, Error>
```

The size of an open file and what else `stat` tells.

### `close`

```kei
pub fn close(fs: Fs, f: File)
```

Closes a file. Closing it again does nothing.

### `lines`

```kei
pub fn lines(p: Str) -> Lines
```

The lines of a file, for `next_line`. A file that does not exist is an
error of the first `next_line`.

### `next_line`

```kei
pub fn next_line(fs: Fs, inout ls: Lines) -> Result<Option<Str>, Error>
```

The next line of a file without its line break (`\n` or `\r\n`), or `None`
after the last one. Memory is needed for one line, not for the file; a line
of more than 1 GiB is an error. A pipe or a terminal has no offsets to
read parts from, so it is held as a whole.

    var ls = fs.lines("access.log")
    while true
        decreases *
    {
        match fs.next_line(io, &ls)? { Some(line) => { .. } None => { break } }
    }

### `reader`

```kei
pub fn reader(p: Str, at: Int) -> Reader
    requires 0 <= at
    ensures offset(result) == at
```

The pieces of a file from the offset `at` on, for `next`. A file that does
not exist is an error of the first `next`.

### `offset`

```kei
pub fn offset(r: Reader) -> Int
    ensures 0 <= result
```

The offset in the file of the next piece.

### `next`

```kei
pub fn next(fs: Fs, inout r: Reader, n: Int) -> Result<Str, Error>
    requires 1 <= n && n <= 1073741824
    ensures match result { Ok(s) => len(s) <= n && offset(r) == offset(old(r)) + len(s), Err(_) => true }
```

The next n bytes of a file; fewer, or "", only where the file ends. Short
pieces are taken from one read of 64 KiB. A pipe or a terminal has no
offsets, so it is an error, as with `read_at`.

    var r = fs.reader("data.bin", 0)
    let head = fs.next(io, &r, 8)?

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
pub fn is_dir(fs: Fs, p: Str) -> Bool {
    return valid(p) && names_dir(fs, p)
}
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

### `truncate`

```kei
pub fn truncate(fs: Fs, p: Str, size: Int) -> Result<Int, Error>
    requires 0 <= size
```

Cuts a file off after `size` bytes, or fills it up to them with zero bytes.
The result is `size`.

### `sync`

```kei
pub fn sync(fs: Fs, p: Str) -> Result<Str, Error>
```

Waits until what was written to a file is on the disk, so that it is still
there after a power failure. A new name (of a file that was made or renamed)
is on the disk after `sync` of its directory. The result is p.

To replace a file so that it always has the old or the new contents: `write`
another file, `sync` it, `rename` it, and `sync` the directory.

### `list`

```kei
pub fn list(fs: Fs, p: Str) -> Result<[Str], Error>
```

The entries of a directory, sorted by name, without `.` and `..`; names
of subdirectories end with `/`.

### `read_beneath`

```kei
pub fn read_beneath(fs: Fs, dir: Str, name: Str) -> Result<Str, Error> {
    return read_any(fs, closed_in("read", dir, name)?)
}
```

The whole contents of a file in `dir`.

### `open_beneath`

```kei
pub fn open_beneath(fs: Fs, dir: Str, name: Str) -> Result<File, Error> {
    return open_any(fs, closed_in("open", dir, name)?)
}
```

Opens a file in `dir` for `read_open`.

### `write_beneath`

```kei
pub fn write_beneath(fs: Fs, dir: Str, name: Str, data: Str) -> Result<Int, Error> {
    return write_any(fs, closed_in("write", dir, name)?, data)
}
```

Creates or truncates a file in `dir` and writes data to it; the result is the
number of bytes written.

### `append_beneath`

```kei
pub fn append_beneath(fs: Fs, dir: Str, name: Str, data: Str) -> Result<Int, Error> {
    return append_any(fs, closed_in("append", dir, name)?, data)
}
```

Appends data to a file in `dir`, creating it if needed; the result is the
number of bytes written.

### `stat_beneath`

```kei
pub fn stat_beneath(fs: Fs, dir: Str, name: Str) -> Result<Info, Error>
```

What `name` is in `dir`. A symbolic link at its end is `Special`.

### `list_beneath`

```kei
pub fn list_beneath(fs: Fs, dir: Str, name: Str) -> Result<[Str], Error> {
    return list_any(fs, closed_in("list", dir, name)?)
}
```

The entries of a directory in `dir`, as `list` gives them. Symbolic links are
among them, without a `/`.

### `mkdir_all_beneath`

```kei
pub fn mkdir_all_beneath(fs: Fs, dir: Str, name: Str) -> Result<Str, Error>
```

Creates a directory in `dir` and any missing parents of it there. The result
is `name`.

### `remove_beneath`

```kei
pub fn remove_beneath(fs: Fs, dir: Str, name: Str) -> Result<Str, Error>
```

Removes a file, an empty directory or a symbolic link in `dir`. The result is
`name`.

### `rename_beneath`

```kei
pub fn rename_beneath(fs: Fs, dir: Str, from: Str, to: Str) -> Result<Str, Error>
```

Renames a file or directory in `dir`, as `rename` does. The result is `to`.

### `sync_beneath`

```kei
pub fn sync_beneath(fs: Fs, dir: Str, name: Str) -> Result<Str, Error>
```

Waits until a file or a directory in `dir` is on the disk, as `sync` does. The
result is `name`.

### `describe`

```kei
pub fn describe(e: Error) -> Str {
    return e.op + " " + e.path + ": " + e.message
}
```

A one-line description of an error, such as
`remove /tmp/x: Directory not empty`.

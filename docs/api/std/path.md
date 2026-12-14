# Package `std/path`

std/path: slash-separated paths, processed purely lexically (no file
system access), written in Kei and proved.

`clean` is the center: it returns the shortest equivalent path, and the
proof shows that its result is always clean and that a clean path comes
back unchanged, so cleaning twice is the same as cleaning once. The other
functions are defined in terms of it. Paths use `/` on every platform.

## Contents

- [`Split`](#split)
- [`LocalPath`](#localpath)
- [`clean_all`](#clean_all)
- [`is_clean`](#is_clean)
- [`no_dotdot_from`](#no_dotdot_from)
- [`local_path`](#local_path)
- [`seg_start`](#seg_start)
- [`dot_at`](#dot_at)
- [`dotdot_at`](#dotdot_at)
- [`clean_at`](#clean_at)
- [`is_clean_path`](#is_clean_path)
- [`clean`](#clean)
- [`is_abs`](#is_abs)
- [`join`](#join)
- [`join_all`](#join_all)
- [`split`](#split-1)
- [`base`](#base)
- [`dir`](#dir)
- [`ext`](#ext)
- [`local`](#local)

## Types

### `Split`

```kei
pub struct Split {
    dir: Str,
    file: Str,
}
```

A path cut after its last slash: `dir + file == p`, and `file` contains
no slash.

### `LocalPath`

```kei
pub type LocalPath = Str where local_path(self)
```

## Specifications

### `clean_all`

```kei
pub spec fn clean_all(p: Str) -> Bool {
    return forall i in 0..len(p): clean_at(p, i)
}
```

### `is_clean`

```kei
pub spec fn is_clean(p: Str) -> Bool {
    return p == "." || (1 <= len(p) && clean_all(p))
}
```

p is the clean form of a path: what `clean` returns.

### `no_dotdot_from`

```kei
pub spec fn no_dotdot_from(p: Str, lo: Int) -> Bool {
    return forall i in lo..len(p): !dotdot_at(p, i)
}
```

### `local_path`

```kei
pub spec fn local_path(p: Str) -> Bool {
    return is_clean(p) && (len(p) == 0 || p[0] != '/') && no_dotdot_from(p, 0)
}
```

A clean relative path that stays below the directory it is joined to: it
is not absolute and has no `..` segment.

## Functions

### `seg_start`

```kei
pub fn seg_start(p: Str, i: Int) -> Bool {
    return 0 <= i && i < len(p) && (i == 0 || p[i - 1] == '/')
}
```

p[i..] starts a segment.

### `dot_at`

```kei
pub fn dot_at(p: Str, i: Int) -> Bool {
    return seg_start(p, i) && p[i] == '.' && (i + 1 == len(p) || p[i + 1] == '/')
}
```

A `.` segment starts at i.

### `dotdot_at`

```kei
pub fn dotdot_at(p: Str, i: Int) -> Bool {
    return seg_start(p, i) && i + 1 < len(p) && p[i] == '.' && p[i + 1] == '.' && (i + 2 == len(p) || p[i + 2] == '/')
}
```

A `..` segment starts at i.

### `clean_at`

```kei
pub fn clean_at(p: Str, i: Int) -> Bool {
    return 0 <= i && i < len(p)
        && (p[i] != '/' || (i + 1 < len(p) && p[i + 1] != '/') || len(p) == 1)
        && !dot_at(p, i)
        && (!dotdot_at(p, i) || (p[0] != '/' && (i == 0 || dotdot_at(p, i - 3))))
}
```

The byte at i keeps p clean: no empty segment, no `.` segment, and `..`
only in a leading run of a relative path.

### `is_clean_path`

```kei
pub fn is_clean_path(p: Str) -> Bool
    ensures result == is_clean(p)
```

p is already clean.

### `clean`

```kei
pub fn clean(p: Str) -> Str
    ensures is_clean(result)
    ensures is_clean(p) ==> result == p
```

The shortest path equivalent to p by purely lexical processing, as in Go's
`path.Clean`: repeated slashes become one, `.` segments are removed, a
`..` segment removes the segment before it (and is dropped at the root),
and the trailing slash is removed. The empty path becomes `.`. Cleaning is
idempotent: a clean path is returned unchanged.

### `is_abs`

```kei
pub fn is_abs(p: Str) -> Bool
    ensures result == (len(p) > 0 && p[0] == '/')
{
    return len(p) > 0 && p[0] == '/'
}
```

p is absolute.

### `join`

```kei
pub fn join(a: Str, b: Str) -> Str
    ensures result == "" || is_clean(result)
    ensures result == "" ==> a == "" && b == ""
```

Joins two paths with a slash and cleans the result. An empty argument is
ignored, and joining two empty paths gives "".

### `join_all`

```kei
pub fn join_all(parts: [Str]) -> Str
    ensures result == "" || is_clean(result)
```

Joins all elements, ignoring empty ones (`join` for any number of parts).

### `split`

```kei
pub fn split(p: Str) -> Split
    ensures result.dir + result.file == p
    ensures forall k in 0..len(result.file): result.file[k] != '/'
    ensures result.dir == "" || result.dir[len(result.dir) - 1] == '/'
```

Splits p after its last slash. For "a/b/c" the parts are "a/b/" and "c";
for "c" they are "" and "c".

### `base`

```kei
pub fn base(p: Str) -> Str
    ensures len(result) >= 1
    ensures result == "/" || (forall k in 0..len(result): result[k] != '/')
```

The last element of p, after trailing slashes are removed: "c" for
"a/b/c/". It is "." for an empty path and "/" for a path of slashes only.

### `dir`

```kei
pub fn dir(p: Str) -> Str
    ensures is_clean(result)
{
    return clean(split(p).dir)
}
```

Everything but the last element of p, cleaned: "a/b" for "a/b/c", "." for
"c" and "/" for "/c".

### `ext`

```kei
pub fn ext(p: Str) -> Str
    ensures result == "" || (result[0] == '.' && len(result) <= len(p) && substr(p, len(p) - len(result), len(p)) == result)
    ensures forall k in 0..len(result): result[k] != '/'
```

The extension of the last element of p, from its last dot: ".gz" for
"a/b.tar.gz", "" when the element has no dot.

### `local`

```kei
pub fn local(p: Str) -> Option<LocalPath>
```

The clean form of p if p stays below the directory it is relative to: p is
not empty, not absolute, and cleaning it leaves no `..`. Check a path from
outside (an archive entry, a request, a configuration file) with `local`
before joining it to a trusted directory.

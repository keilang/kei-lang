# Package `std/strings`

std/strings: searching, splitting, trimming and rewriting strings,
written in Kei and proved.

A `Str` is a byte string, so these functions work on bytes: case
conversion and whitespace are ASCII only, and positions are byte offsets.
Searches return `Option<Int>` instead of -1, so "not found" cannot be used
as a position by mistake.

## Contents

- [`Cut`](#cut)
- [`first_from`](#first_from)
- [`last_from`](#last_from)
- [`count_from`](#count_from)
- [`has_prefix`](#has_prefix)
- [`has_suffix`](#has_suffix)
- [`at`](#at)
- [`index`](#index)
- [`last_index`](#last_index)
- [`index_byte`](#index_byte)
- [`contains`](#contains)
- [`count`](#count)
- [`split`](#split)
- [`cut`](#cut-1)
- [`join`](#join)
- [`is_space`](#is_space)
- [`trim_space`](#trim_space)
- [`trim_prefix`](#trim_prefix)
- [`trim_suffix`](#trim_suffix)
- [`fields`](#fields)
- [`replace_all`](#replace_all)
- [`is_upper`](#is_upper)
- [`is_lower`](#is_lower)
- [`lower_byte`](#lower_byte)
- [`upper_byte`](#upper_byte)
- [`to_lower`](#to_lower)
- [`to_upper`](#to_upper)
- [`equal_fold`](#equal_fold)
- [`repeat`](#repeat)

## Types

### `Cut`

```kei
pub struct Cut {
    before: Str,
    after: Str,
}
```

## Specifications

### `first_from`

```kei
pub spec fn first_from(s: Str, sub: Str, i: Int) -> Int decreases if i < 0 { 0 } else { len(s) - i + 1 } {
    return if i < 0 || i > len(s) - len(sub) { -1 } else if substr(s, i, i + len(sub)) == sub { i } else { first_from(s, sub, i + 1) }
}
```

The first position at or after i where sub occurs in s, or -1. A
recursive spec fn, so that the contracts below need no quantifier over
positions (which the solver handles less reliably).

### `last_from`

```kei
pub spec fn last_from(s: Str, sub: Str, i: Int) -> Int decreases if i < 0 { 0 } else { i + 1 } {
    return if i < 0 { -1 } else if i <= len(s) - len(sub) && substr(s, i, i + len(sub)) == sub { i } else { last_from(s, sub, i - 1) }
}
```

The last position at or before i where sub occurs in s, or -1.

### `count_from`

```kei
pub spec fn count_from(s: Str, sub: Str, i: Int) -> Int decreases if i < 0 || len(sub) < 1 { 0 } else { len(s) - i + 1 } {
    return if i < 0 || len(sub) < 1 || i > len(s) - len(sub) { 0 } else if substr(s, i, i + len(sub)) == sub { 1 + count_from(s, sub, i + len(sub)) } else { count_from(s, sub, i + 1) }
}
```

The number of non-overlapping occurrences of sub in s from i on, taken
from the left.

## Functions

### `has_prefix`

```kei
pub fn has_prefix(s: Str, p: Str) -> Bool
    ensures result == (len(p) <= len(s) && substr(s, 0, len(p)) == p)
{
    return len(p) <= len(s) && substr(s, 0, len(p)) == p
}
```

s starts with p.

### `has_suffix`

```kei
pub fn has_suffix(s: Str, p: Str) -> Bool
    ensures result == (len(p) <= len(s) && substr(s, len(s) - len(p), len(s)) == p)
{
    return len(p) <= len(s) && substr(s, len(s) - len(p), len(s)) == p
}
```

s ends with p.

### `at`

```kei
pub fn at(s: Str, sub: Str, i: Int) -> Bool
    ensures result == (0 <= i && i <= len(s) - len(sub) && substr(s, i, i + len(sub)) == sub)
{
    return 0 <= i && i <= len(s) - len(sub) && substr(s, i, i + len(sub)) == sub
}
```

sub occurs in s at i.

### `index`

```kei
pub fn index(s: Str, sub: Str) -> Option<Int>
    ensures match result { Some(i) => at(s, sub, i) && i == first_from(s, sub, 0), None => first_from(s, sub, 0) == -1 }
```

The first position of sub in s (0 for an empty sub).

### `last_index`

```kei
pub fn last_index(s: Str, sub: Str) -> Option<Int>
    ensures match result { Some(i) => at(s, sub, i) && i == last_from(s, sub, len(s) - len(sub)), None => last_from(s, sub, len(s) - len(sub)) == -1 }
```

The last position of sub in s (len(s) for an empty sub).

### `index_byte`

```kei
pub fn index_byte(s: Str, c: Int) -> Option<Int>
    ensures match result { Some(i) => 0 <= i && i < len(s) && s[i] == c, None => forall k in 0..len(s): s[k] != c }
```

The first position of the byte c in s.

### `contains`

```kei
pub fn contains(s: Str, sub: Str) -> Bool
```

### `count`

```kei
pub fn count(s: Str, sub: Str) -> Int
    requires 1 <= len(sub)
    ensures 0 <= result && result <= len(s)
    ensures result == count_from(s, sub, 0)
```

The number of non-overlapping occurrences of sub (which must not be empty).

### `split`

```kei
pub fn split(s: Str, sep: Str) -> [Str]
    requires 1 <= len(sep)
    ensures 1 <= len(result) && len(result) <= len(s) + 1
    ensures len(result) == count_from(s, sep, 0) + 1
```

The parts of s between occurrences of sep (which must not be empty).
There is always at least one part, and at most one more than s has
bytes; "a,,b" gives "a", "", "b".

### `cut`

```kei
pub fn cut(s: Str, sep: Str) -> Option<Cut>
    ensures match result { Some(c) => len(c.before) + len(sep) + len(c.after) == len(s), None => true }
```

The text before and after the first sep, or None if sep does not occur.

### `join`

```kei
pub fn join(xs: [Str], sep: Str) -> Str
```

The elements of xs with sep between them.

### `is_space`

```kei
pub fn is_space(c: Int) -> Bool {
    return c == 32 || (9 <= c && c <= 13)
}
```

Space, tab, newline, carriage return, vertical tab or form feed.

### `trim_space`

```kei
pub fn trim_space(s: Str) -> Str
    ensures len(result) <= len(s)
    ensures len(result) == 0 || (!is_space(result[0]) && !is_space(result[len(result) - 1]))
```

s without leading and trailing ASCII whitespace.

### `trim_prefix`

```kei
pub fn trim_prefix(s: Str, p: Str) -> Str
    ensures len(result) <= len(s)
```

s without the prefix p, if it has it.

### `trim_suffix`

```kei
pub fn trim_suffix(s: Str, p: Str) -> Str
    ensures len(result) <= len(s)
```

s without the suffix p, if it has it.

### `fields`

```kei
pub fn fields(s: Str) -> [Str]
    ensures len(result) <= len(s)
```

The words of s: runs of bytes between ASCII whitespace; there are at
most as many as s has bytes.

### `replace_all`

```kei
pub fn replace_all(s: Str, old: Str, new: Str) -> Str
    requires 1 <= len(old)
```

s with every non-overlapping occurrence of old (not empty) replaced by new.

### `is_upper`

```kei
pub fn is_upper(c: Int) -> Bool {
    return 'A' <= c && c <= 'Z'
}
```

### `is_lower`

```kei
pub fn is_lower(c: Int) -> Bool {
    return 'a' <= c && c <= 'z'
}
```

### `lower_byte`

```kei
pub fn lower_byte(c: Int) -> Int
    ensures (is_upper(c) ==> result == c + 32) && (!is_upper(c) ==> result == c)
```

### `upper_byte`

```kei
pub fn upper_byte(c: Int) -> Int
    ensures (is_lower(c) ==> result == c - 32) && (!is_lower(c) ==> result == c)
```

### `to_lower`

```kei
pub fn to_lower(s: Str) -> Str
    ensures len(result) == len(s)
    ensures forall i in 0..len(s): (is_upper(s[i]) ==> result[i] == s[i] + 32) && (!is_upper(s[i]) ==> result[i] == s[i])
```

ASCII lowercase.

### `to_upper`

```kei
pub fn to_upper(s: Str) -> Str
    ensures len(result) == len(s)
    ensures forall i in 0..len(s): (is_lower(s[i]) ==> result[i] == s[i] - 32) && (!is_lower(s[i]) ==> result[i] == s[i])
```

ASCII uppercase.

### `equal_fold`

```kei
pub fn equal_fold(a: Str, b: Str) -> Bool
    ensures result ==> len(a) == len(b)
```

a and b are equal ignoring ASCII case.

### `repeat`

```kei
pub fn repeat(s: Str, n: Int, max: Int) -> Option<Str>
    requires 0 <= n && 0 <= max
    ensures match result { Some(r) => len(r) <= max, None => true }
```

n copies of s. Fails (None) when the result would exceed `max` bytes, so
a large n cannot exhaust memory by accident.

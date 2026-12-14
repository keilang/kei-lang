# Package `std/json`

std/json: JSON (RFC 8259) values, a strict parser and an encoder, written
in Kei and proved free of out-of-bounds access, overflow and
non-termination.

The parser follows the strict defaults of Go's encoding/json/v2: input
that is not valid UTF-8, an object with a duplicate key, an escape for a
lone UTF-16 surrogate, a byte order mark, trailing data and nesting deeper
than `max_depth` are all rejected with the offset of the offending byte,
never repaired. Numbers keep their exact text (`Num("1.50")`), so nothing
is rounded; `as_int` converts integers.

## Contents

- [`Json`](#json)
- [`Member`](#member)
- [`JsonError`](#jsonerror)
- [`Options`](#options)
- [`defaults`](#defaults)
- [`is_number`](#is_number)
- [`parse`](#parse)
- [`parse_with`](#parse_with)
- [`encode`](#encode)
- [`int`](#int)
- [`number`](#number)
- [`get`](#get)
- [`at`](#at)
- [`size`](#size)
- [`as_str`](#as_str)
- [`as_bool`](#as_bool)
- [`as_int`](#as_int)
- [`is_null`](#is_null)
- [`equal`](#equal)

## Types

### `Json`

```kei
pub enum Json {
    Null,
    Bool(Bool),
    // the number's text, as written (always valid JSON number syntax when
    // it comes from `parse`; `encode` checks values built by hand)
    Num(Str),
    // decoded text: UTF-8, escapes resolved
    Text(Str),
    Arr([Json]),
    // members in input order; `parse` never produces duplicate keys
    Obj([Member]),
}
```

### `Member`

```kei
pub struct Member {
    key: Str,
    value: Json,
}
```

### `JsonError`

```kei
pub struct JsonError {
    at: Int,
    reason: Str,
}
```

Why parsing or encoding failed: the offset of the offending byte in the
input (for `encode`, 0) and a short reason.

### `Options`

```kei
pub struct Options {
    // objects and arrays nested deeper than this are rejected
    max_depth: Int,
    // longer input is rejected before parsing
    max_bytes: Int,
}
```

## Functions

### `defaults`

```kei
pub fn defaults() -> Options
    ensures 1 <= result.max_depth && result.max_depth <= 100000 && 0 <= result.max_bytes
{
    return Options { max_depth: 1000, max_bytes: 16777216 }
}
```

1000 levels of nesting and 16 MiB of input.

### `is_number`

```kei
pub fn is_number(t: Str) -> Bool {
    return number_end(t, 0) == len(t)
}
```

Whether t is exactly one JSON number.

### `parse`

```kei
pub fn parse(s: Str) -> Result<Json, JsonError> {
    return parse_with(s, defaults())
}
```

Parses one JSON value with the default options.

### `parse_with`

```kei
pub fn parse_with(s: Str, o: Options) -> Result<Json, JsonError>
    ensures match result { Ok(v) => true, Err(e) => 0 <= e.at && e.at <= len(s) }
```

Parses one JSON value, optionally surrounded by whitespace.

### `encode`

```kei
pub fn encode(v: Json) -> Result<Str, JsonError>
```

The value as compact JSON text. Fails for a number whose text is not a
JSON number, a string or key that is not valid UTF-8, an object with a
duplicate key, or nesting deeper than 10000 levels, so the output always
parses back to the same value.

### `int`

```kei
pub fn int(n: Int) -> Json {
    return Num(to_str(n))
}
```

An integer as a JSON number.

### `number`

```kei
pub fn number(t: Str) -> Option<Json>
```

A number from its text, if the text is a JSON number.

### `get`

```kei
pub fn get(v: Json, key: Str) -> Option<Json>
```

The value of `key` in an object.

### `at`

```kei
pub fn at(v: Json, k: Int) -> Option<Json>
```

The k-th element of an array.

### `size`

```kei
pub fn size(v: Json) -> Int
    ensures result >= 0
```

The number of elements of an array or members of an object; 0 otherwise.

### `as_str`

```kei
pub fn as_str(v: Json) -> Option<Str>
```

### `as_bool`

```kei
pub fn as_bool(v: Json) -> Option<Bool>
```

### `as_int`

```kei
pub fn as_int(v: Json) -> Option<Int>
```

An integer number (no fraction or exponent) that fits in an Int.

### `is_null`

```kei
pub fn is_null(v: Json) -> Bool {
    return v is Null
}
```

### `equal`

```kei
pub fn equal(a: Json, b: Json) -> Bool {
    return same(a, b, 10000)
}
```

Whether a and b are the same value (numbers compare by text; object
members in order). Values nested deeper than 10000 levels compare unequal.

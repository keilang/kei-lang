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

A type of your own that declares `Json` is read and written as it stands:

    struct Config: Json { name: Str, port: Port, note: Option<Str> }

    let c: Config = json.decode(text)?
    let s = json.encode(c)?

## Contents

- [`Json`](#json)
- [`Member`](#member)
- [`JsonError`](#jsonerror)
- [`Options`](#options)
- [`Schema`](#schema)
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
- [`to_json`](#to_json)
- [`from_json`](#from_json)
- [`schema`](#schema-1)
- [`decode`](#decode)
- [`decode_with`](#decode_with)
- [`describe`](#describe)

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
    path: Str,
}
```

Why parsing, encoding or reading a value failed: a short reason, and where.
`at` is the offset of the offending byte in text that is not JSON, else 0;
`path` leads to the part of a value that is not what a type asks for
(`db.pool`, `tags[2]`), else it is empty.

### `Options`

```kei
pub struct Options {
    // objects and arrays nested deeper than this are rejected
    max_depth: Int,
    // longer input is rejected before parsing
    max_bytes: Int,
    // members that a type has no field for are passed over; `false` makes
    // them an error, which finds a misspelt key in a file written by hand
    unknown_keys: Bool,
}
```

### `Schema`

```kei
pub struct Schema<T> {
    value: Json,
}
```

What values of type T look like in JSON, as a JSON Schema: for the tools of
an AI model, an OpenAPI document or an editor. The comments above a type and
its fields are the descriptions.

    let s: json.Schema<Config> = json.schema()
    let text = json.encode(s.value)?

## Functions

### `defaults`

```kei
pub fn defaults() -> Options
    ensures 1 <= result.max_depth && result.max_depth <= 100000 && 0 <= result.max_bytes
{
    return Options { max_depth: 1000, max_bytes: 16777216, unknown_keys: true }
}
```

1000 levels of nesting and 16 MiB of input; unknown keys are passed over.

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
pub fn encode<T: Json>(x: T) -> Result<Str, JsonError>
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

### `to_json`

```kei
pub fn to_json<T: Json>(x: T) -> Json {
    return __json_from(x)
}
```

x as a JSON value.

### `from_json`

```kei
pub fn from_json<T: Json>(v: Json, o: Options) -> Result<T, JsonError> {
    return __json_into(v, o)
}
```

The value of type T that v stands for. It is an error for a field to be
missing (unless it is an `Option`), to have another kind of value, or not
to satisfy its type.

### `schema`

```kei
pub fn schema<T: Json>() -> Schema<T> {
    return __json_schema()
}
```

### `decode`

```kei
pub fn decode<T: Json>(s: Str) -> Result<T, JsonError> {
    return decode_with(s, defaults())
}
```

Reads a value of type T from JSON text with the default options.

### `decode_with`

```kei
pub fn decode_with<T: Json>(s: Str, o: Options) -> Result<T, JsonError>
```

### `describe`

```kei
pub fn describe(e: JsonError) -> Str
```

What went wrong, in one line for a person.

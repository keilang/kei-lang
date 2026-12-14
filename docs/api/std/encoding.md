# Package `std/encoding`

std/encoding: hex, base64 (RFC 4648), UTF-8 validation (RFC 3629) and
percent-encoding (RFC 3986), written in Kei and proved.

A byte string is a `Str` (every element is a byte, 0..255). Encoders are
total and proved to emit only their alphabet. Decoders are strict: input
that is malformed, ambiguous or not in canonical form is rejected with the
offset of the first offending byte, never repaired or skipped, so two
different encodings never decode to the same bytes by accident.

## Contents

- [`DecodeError`](#decodeerror)
- [`lower_hex`](#lower_hex)
- [`base64_text`](#base64_text)
- [`percent_text`](#percent_text)
- [`is_hex_digit`](#is_hex_digit)
- [`is_lower_hex`](#is_lower_hex)
- [`hex_value`](#hex_value)
- [`hex_encode`](#hex_encode)
- [`hex_decode`](#hex_decode)
- [`is_base64_char`](#is_base64_char)
- [`base64_encode`](#base64_encode)
- [`base64url_encode`](#base64url_encode)
- [`base64_decode`](#base64_decode)
- [`base64url_decode`](#base64url_decode)
- [`utf8_width`](#utf8_width)
- [`utf8_error`](#utf8_error)
- [`is_utf8`](#is_utf8)
- [`is_unreserved`](#is_unreserved)
- [`percent_encode`](#percent_encode)
- [`percent_decode`](#percent_decode)

## Types

### `DecodeError`

```kei
pub struct DecodeError {
    at: Int,
}
```

Why a decoder rejected its input: the offset of the first byte that makes
the input invalid (`len(input)` when the input ends early). Decoders return
`Result<Str, DecodeError>`: `Ok(bytes)` or `Err(DecodeError { at })`.

## Specifications

### `lower_hex`

```kei
pub spec fn lower_hex(s: Str) -> Bool {
    return forall i in 0..len(s): is_lower_hex(s[i])
}
```

### `base64_text`

```kei
pub spec fn base64_text(s: Str, url: Bool) -> Bool {
    return forall i in 0..len(s): is_base64_char(s[i], url) || (!url && s[i] == '=')
}
```

### `percent_text`

```kei
pub spec fn percent_text(s: Str) -> Bool {
    return forall i in 0..len(s): is_unreserved(s[i]) || s[i] == '%' || is_upper_hex(s[i])
}
```

## Functions

### `is_hex_digit`

```kei
pub fn is_hex_digit(c: Int) -> Bool {
    return ('0' <= c && c <= '9') || ('a' <= c && c <= 'f') || ('A' <= c && c <= 'F')
}
```

### `is_lower_hex`

```kei
pub fn is_lower_hex(c: Int) -> Bool {
    return ('0' <= c && c <= '9') || ('a' <= c && c <= 'f')
}
```

### `hex_value`

```kei
pub fn hex_value(c: Int) -> Int
    ensures -1 <= result && result <= 15
    ensures (result >= 0) == is_hex_digit(c)
```

The value of a hex digit (either case), or -1.

### `hex_encode`

```kei
pub fn hex_encode(s: Str) -> Str
    ensures len(result) == 2 * len(s)
    ensures lower_hex(result)
```

Lowercase hex, two digits per byte.

### `hex_decode`

```kei
pub fn hex_decode(s: Str) -> Result<Str, DecodeError>
```

Accepts either case; rejects odd lengths and anything that is not a digit.

### `is_base64_char`

```kei
pub fn is_base64_char(c: Int, url: Bool) -> Bool {
    return ('A' <= c && c <= 'Z') || ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
        || (!url && (c == '+' || c == '/')) || (url && (c == '-' || c == '_'))
}
```

### `base64_encode`

```kei
pub fn base64_encode(s: Str) -> Str
    ensures base64_text(result, false)
{
    return b64_encode(s, false)
}
```

Standard base64 with `=` padding.

### `base64url_encode`

```kei
pub fn base64url_encode(s: Str) -> Str
    ensures base64_text(result, true)
    ensures forall i in 0..len(result): result[i] != '='
{
    return b64_encode(s, true)
}
```

URL-safe base64 (`-` and `_`) without padding, as used in URLs and JWTs.

### `base64_decode`

```kei
pub fn base64_decode(s: Str) -> Result<Str, DecodeError>
```

Standard base64. The input must be padded to a multiple of four with `=`,
padding appears only at the end, and unused bits must be zero.

### `base64url_decode`

```kei
pub fn base64url_decode(s: Str) -> Result<Str, DecodeError>
```

URL-safe base64 without padding (a `=` is rejected). Unused bits must be zero.

### `utf8_width`

```kei
pub fn utf8_width(s: Str, i: Int) -> Int
    requires 0 <= i && i < len(s)
    ensures 0 <= result && result <= 4 && result <= len(s) - i
```

The length (1..4) of the well-formed UTF-8 sequence starting at i, or 0.
Rejects overlong forms, surrogates (U+D800..U+DFFF) and values past U+10FFFF.

### `utf8_error`

```kei
pub fn utf8_error(s: Str) -> Int
    ensures -1 <= result && result < len(s)
```

The offset of the first byte that does not start a well-formed UTF-8
sequence, or -1 when s is valid UTF-8.

### `is_utf8`

```kei
pub fn is_utf8(s: Str) -> Bool {
    return utf8_error(s) == -1
}
```

### `is_unreserved`

```kei
pub fn is_unreserved(c: Int) -> Bool {
    return ('A' <= c && c <= 'Z') || ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
        || c == '-' || c == '.' || c == '_' || c == '~'
}
```

unreserved = ALPHA / DIGIT / "-" / "." / "_" / "~"

### `percent_encode`

```kei
pub fn percent_encode(s: Str) -> Str
    ensures percent_text(result)
```

Encodes every byte except the unreserved ones as `%XX` (uppercase), so the
result is safe in any URL component, including a path segment or a query value.

### `percent_decode`

```kei
pub fn percent_decode(s: Str) -> Result<Str, DecodeError>
```

Decodes `%XX` (either case). A `%` not followed by two hex digits is
rejected; every other byte is kept as it is (`+` stays `+`).

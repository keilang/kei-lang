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
- [`Width`](#width)
- [`lower_hex`](#lower_hex)
- [`base64_text`](#base64_text)
- [`percent_text`](#percent_text)
- [`html_text`](#html_text)
- [`highest`](#highest)
- [`be_value`](#be_value)
- [`le_value`](#le_value)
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
- [`html_escape`](#html_escape)
- [`be_bytes`](#be_bytes)
- [`le_bytes`](#le_bytes)
- [`be_int`](#be_int)
- [`le_int`](#le_int)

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

### `Width`

```kei
pub type Width = Int where 1 <= self && self <= 8
```

How many bytes a number takes: 1, 2, 4 and 8 are common.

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

### `html_text`

```kei
pub spec fn html_text(s: Str) -> Bool {
    return forall i in 0..len(s): s[i] != '<' && s[i] != '>' && s[i] != '"' && s[i] != '\''
}
```

Without the characters that end a text or a quoted attribute in HTML.

### `highest`

```kei
pub spec fn highest(width: Int) -> Int {
    return if width <= 0 { 0 } else if width == 1 { 255 } else if width == 2 { 65535 } else if width == 3 { 16777215 } else if width == 4 { 4294967295 } else if width == 5 { 1099511627775 } else if width == 6 { 281474976710655 } else if width == 7 { 72057594037927935 } else { 9223372036854775807 }
}
```

The highest number that fits; for 8 bytes, the highest `Int`.

### `be_value`

```kei
pub spec fn be_value(s: Str, at: Int, n: Int) -> Int decreases if n > 0 { n } else { 0 } {
    return if n <= 0 || at < 0 || at + n > len(s) { 0 } else { be_value(s, at, n - 1) * 256 + s[at + n - 1] }
}
```

The number in n bytes of s from `at` on, the highest byte first.

### `le_value`

```kei
pub spec fn le_value(s: Str, at: Int, n: Int) -> Int decreases if n > 0 { n } else { 0 } {
    return if n <= 0 || at < 0 || at + n > len(s) { 0 } else { s[at] + 256 * le_value(s, at + 1, n - 1) }
}
```

The same, the lowest byte first.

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

### `html_escape`

```kei
pub fn html_escape(s: Str) -> Str
    ensures html_text(result)
```

Writes `&`, `<`, `>`, `"` and `'` as character references, so that a text
from somebody else is shown as it is, and is not read as markup. The result
belongs between tags or in a quoted attribute; the address in an `href` also
needs `percent_encode`.

### `be_bytes`

```kei
pub fn be_bytes(n: Int, width: Width) -> Str
    requires 0 <= n && n <= highest(width)
    ensures len(result) == width && be_value(result, 0, width) == n
    decreases width
```

n in `width` bytes, the highest first ("big endian"), as in network formats.

### `le_bytes`

```kei
pub fn le_bytes(n: Int, width: Width) -> Str
    requires 0 <= n && n <= highest(width)
    ensures len(result) == width && le_value(result, 0, width) == n
    decreases width
```

n in `width` bytes, the lowest first ("little endian"), as most processors
and many file formats have them.

### `be_int`

```kei
pub fn be_int(s: Str, at: Int, width: Width) -> Int
    requires 0 <= at && at + width <= len(s) && (width == 8 ==> s[at] < 128)
    ensures result == be_value(s, at, width) && 0 <= result && result <= highest(width)
```

The number in the `width` bytes of s from `at` on, the highest first. Eight
bytes fit an `Int` only if the highest is below 128.

### `le_int`

```kei
pub fn le_int(s: Str, at: Int, width: Width) -> Int
    requires 0 <= at && at + width <= len(s) && (width == 8 ==> s[at + 7] < 128)
    ensures result == le_value(s, at, width) && 0 <= result && result <= highest(width)
```

The number in the `width` bytes of s from `at` on, the lowest first. Eight
bytes fit an `Int` only if the highest is below 128.

# Package `std/strconv`

std/strconv: converting numbers and quoted strings to and from text,
written in Kei and proved.

Parsers are strict and return `Result`: no leading or trailing spaces, no
`+` sign, no leading zeros beyond a single `0`, and values outside the
64-bit range are `OutOfRange` instead of wrapping around.

## Contents

- [`ParseError`](#parseerror)
- [`quoted`](#quoted)
- [`is_digit`](#is_digit)
- [`parse_int`](#parse_int)
- [`format_int`](#format_int)
- [`parse_float`](#parse_float)
- [`parse_bool`](#parse_bool)
- [`format_bool`](#format_bool)
- [`is_plain`](#is_plain)
- [`quote`](#quote)
- [`unquote`](#unquote)

## Types

### `ParseError`

```kei
pub enum ParseError {
    // the input is empty
    Empty,
    // the byte at this offset is not allowed here
    Invalid(Int),
    // the number does not fit in 64 bits
    OutOfRange,
}
```

## Specifications

### `quoted`

```kei
pub spec fn quoted(s: Str) -> Bool {
    return 2 <= len(s) && s[0] == 34 && s[len(s) - 1] == 34 && (forall i in 0..len(s): s[i] >= 32 && s[i] != 127)
}
```

The output of `quote` never contains a control byte, so a quoted value
cannot forge extra lines in a log.

## Functions

### `is_digit`

```kei
pub fn is_digit(c: Int) -> Bool {
    return '0' <= c && c <= '9'
}
```

### `parse_int`

```kei
pub fn parse_int(s: Str) -> Result<Int, ParseError>
```

A decimal integer: `0`, `-7`, `42`, between -2^63 and 2^63 - 1.

### `format_int`

```kei
pub fn format_int(n: Int) -> Str
    ensures 1 <= len(result) && len(result) <= 21
    ensures forall i in 0..len(result): is_digit(result[i]) || (i == 0 && result[i] == '-')
```

The decimal digits of n (with `-` when negative).

### `parse_float`

```kei
pub fn parse_float(s: Str) -> Result<F64, ParseError>
```

A number as JSON writes it (`2`, `-0.5`, `1.5e-9`), as the nearest `F64`;
`OutOfRange` if that would be infinite. It reads back what `to_str` writes.

### `parse_bool`

```kei
pub fn parse_bool(s: Str) -> Result<Bool, ParseError>
```

### `format_bool`

```kei
pub fn format_bool(b: Bool) -> Str
```

### `is_plain`

```kei
pub fn is_plain(c: Int) -> Bool {
    return (32 <= c && c <= 126 && c != 34 && c != 92) || 128 <= c
}
```

A byte that `quote` writes as it is: printable ASCII except `"` and `\`,
and every byte of 128 or more (so UTF-8 text stays readable).

### `quote`

```kei
pub fn quote(s: Str) -> Str
    ensures quoted(result)
```

s in double quotes, with `"` and `\` escaped and control bytes written as
`\n`, `\t`, `\r` or `\xHH`.

### `unquote`

```kei
pub fn unquote(s: Str) -> Result<Str, ParseError>
```

The inverse of `quote`: accepts exactly the escapes it writes (and `\xHH`
in either case). `Invalid(i)` points at the offending byte.

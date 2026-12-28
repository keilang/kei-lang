# Package `std/bigint`

std/bigint: whole numbers without a limit on their size, written in Kei and
proved.

`value(x)` is the number that x stands for, as a mathematical integer, and
every contract speaks about it: `value(mul(a, b)) == value(a) * value(b)`
holds for all a and b, since nothing overflows. A number has one form:
in a contract, `a == b` and `value(a) == value(b)` say the same. Code
compares with `compare`.

`div_rem` cuts toward zero, like `/` and `%` on `Int`.

## Contents

- [`BigInt`](#bigint)
- [`Division`](#division)
- [`value`](#value)
- [`byte_at`](#byte_at)
- [`digits`](#digits)
- [`is_number`](#is_number)
- [`number`](#number)
- [`power`](#power)
- [`sign`](#sign)
- [`is_even`](#is_even)
- [`from_int`](#from_int)
- [`neg`](#neg)
- [`abs`](#abs)
- [`add`](#add)
- [`sub`](#sub)
- [`compare`](#compare)
- [`mul`](#mul)
- [`div_rem`](#div_rem)
- [`format`](#format)
- [`from_digits`](#from_digits)
- [`parse`](#parse)
- [`to_int`](#to_int)
- [`pow`](#pow)
- [`power_of_ten`](#power_of_ten)
- [`same`](#same)
- [`digits_next`](#digits_next)
- [`digits_same`](#digits_same)
- [`digits_split`](#digits_split)

## Types

### `BigInt`

```kei
pub opaque struct BigInt: Eq(equal) + Show(format) + Json(format, of_text) { .. }
```

A whole number of any size. One of at most 18 digits needs no array.
`to_str` gives its digits, and in JSON it is a string of them: many programs
round a JSON number of more than 15.

### `Division`

```kei
pub struct Division { quotient: BigInt, remainder: BigInt }
```

## Specifications

### `value`

```kei
pub opaque spec fn value(x: BigInt) -> Int
```

The number that x stands for.

### `byte_at`

```kei
pub spec fn byte_at(s: Str, i: Int) -> Int {
    return if 0 <= i && i < len(s) { s[i] } else { 0 }
}
```

### `digits`

```kei
pub spec fn digits(s: Str, lo: Int, hi: Int) -> Int decreases if hi > lo { hi - lo } else { 0 } {
    return if hi <= lo { 0 } else { digits(s, lo, hi - 1) * 10 + byte_at(s, hi - 1) - '0' }
}
```

The number that the digits of s from lo up to (not including) hi say.

### `is_number`

```kei
pub spec fn is_number(s: Str) -> Bool {
    return start(s) < len(s) && (s[start(s)] == '0' ==> len(s) == start(s) + 1) && forall i in start(s)..len(s): '0' <= s[i] && s[i] <= '9'
}
```

Whether s is a whole number: digits without needless zeros in front, and a
`-` before them for a negative one.

### `number`

```kei
pub spec fn number(s: Str) -> Int {
    return signed(start(s) == 1, digits(s, start(s), len(s)))
}
```

The number that s says.

### `power`

```kei
pub spec fn power(b: Int, n: Int) -> Int decreases if n > 0 { n } else { 0 } {
    return if n <= 0 { 1 } else { power(b, n - 1) * b }
}
```

b multiplied n times.

## Functions

### `sign`

```kei
pub fn sign(x: BigInt) -> Int
    ensures result == (if value(x) < 0 { -1 } else { if value(x) > 0 { 1 } else { 0 } })
```

-1, 0 or 1 as x is less than, equal to or greater than zero.

### `is_even`

```kei
pub fn is_even(x: BigInt) -> Bool
    ensures result == (value(x) % 2 == 0)
```

### `from_int`

```kei
pub fn from_int(n: Int) -> BigInt
    ensures value(result) == n
```

### `neg`

```kei
pub fn neg(x: BigInt) -> BigInt
    ensures value(result) == -value(x)
```

### `abs`

```kei
pub fn abs(x: BigInt) -> BigInt
    ensures value(result) == (if value(x) < 0 { -value(x) } else { value(x) })
```

### `add`

```kei
pub fn add(a: BigInt, b: BigInt) -> BigInt
    ensures value(result) == value(a) + value(b)
```

### `sub`

```kei
pub fn sub(a: BigInt, b: BigInt) -> BigInt
    ensures value(result) == value(a) - value(b)
{
    return add(a, neg(b))
}
```

### `compare`

```kei
pub fn compare(a: BigInt, b: BigInt) -> Int
    ensures (result < 0) == (value(a) < value(b)) && (result > 0) == (value(a) > value(b))
    ensures (result == 0) == (a == b)
```

Negative, zero or positive as a is less than, equal to or greater than b.

### `mul`

```kei
pub fn mul(a: BigInt, b: BigInt) -> BigInt
    ensures value(result) == value(a) * value(b)
```

### `div_rem`

```kei
pub fn div_rem(a: BigInt, b: BigInt) -> Division
    requires value(b) != 0
    ensures value(result.quotient) == value(a) / value(b)
    ensures value(result.remainder) == value(a) % value(b)
    ensures value(a) == value(result.quotient) * value(b) + value(result.remainder)
```

The quotient of a and b, cut toward zero, and what is left: it has the
sign of a.

### `format`

```kei
pub fn format(x: BigInt) -> Str
    ensures is_number(result) && number(result) == value(x) && (result[0] == '-') == (value(x) < 0)
```

The digits of x, with `-` in front of a negative number.

### `from_digits`

```kei
pub fn from_digits(s: Str, lo: Int, hi: Int) -> BigInt
    requires 0 <= lo && lo <= hi && hi <= len(s) && forall i in lo..hi: '0' <= s[i] && s[i] <= '9'
    ensures value(result) == digits(s, lo, hi)
```

The number that the digits of s from lo up to (not including) hi say. Zeros
in front do not matter, and no digits are 0.

### `parse`

```kei
pub fn parse(s: Str) -> Result<BigInt, strconv.ParseError>
    ensures match result { Ok(x) => is_number(s) && value(x) == number(s), Err(_) => !is_number(s) }
```

Reads a whole number: `0`, `-7`, `123456789012345678901234567890`. As
strict as `strconv.parse_int`, but no number is too large.

### `to_int`

```kei
pub fn to_int(x: BigInt) -> Option<Int>
    ensures match result { Some(n) => n == value(x), None => value(x) < -9223372036854775808 || value(x) > 9223372036854775807 }
```

x as an `Int`, or `None` if it does not fit in 64 bits.

### `pow`

```kei
pub fn pow(b: BigInt, n: Int) -> BigInt
    requires n >= 0
    ensures value(result) == power(value(b), n)
```

### `power_of_ten`

```kei
pub fn power_of_ten(k: Int) -> BigInt
    requires k >= 0
    ensures value(result) == power(10, k)
```

10 to the power k, without a multiplication: k / 9 limbs of zeros and one
more.

## Lemmas

### `same`

```kei
pub lemma fn same(a: BigInt, b: BigInt)
    requires value(a) == value(b)
    ensures a == b
```

Two values that stand for the same number are equal.

### `digits_next`

```kei
pub lemma fn digits_next(s: Str, lo: Int, hi: Int)
    requires lo <= hi
    ensures digits(s, lo, hi + 1) == digits(s, lo, hi) * 10 + byte_at(s, hi) - '0'
```

### `digits_same`

```kei
pub lemma fn digits_same(s: Str, t: Str, lo: Int, hi: Int)
    requires 0 <= lo && lo <= hi && forall i in lo..hi: byte_at(s, i) == byte_at(t, i)
    ensures digits(s, lo, hi) == digits(t, lo, hi)
    decreases hi - lo
```

### `digits_split`

```kei
pub lemma fn digits_split(s: Str, lo: Int, mid: Int, hi: Int)
    requires 0 <= lo && lo <= mid && mid <= hi
    ensures digits(s, lo, hi) == digits(s, lo, mid) * power(10, hi - mid) + digits(s, mid, hi)
    decreases hi - mid
```

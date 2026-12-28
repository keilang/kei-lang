# Package `std/decimal`

std/decimal: decimal numbers that are never cut off on their own, written in
Kei and proved. For money, rates and measured values.

`add`, `sub` and `mul` are exact. Only `div` and `round` round, and the
caller says to how many places after the point and which way: there is no
default. A number has one form, so 1.0 and 1.00 are the same value; `fixed`
writes the zeros.

The contracts count in units: `units(x, n)` is x in units of 0.1 to the
power n, a whole number for every n from `scale(x)` on. For 1.25,
`units(x, 2)` is 125 and `units(x, 3)` is 1250.

## Contents

- [`Places`](#places)
- [`Decimal`](#decimal)
- [`Rounding`](#rounding)
- [`scale`](#scale)
- [`ten`](#ten)
- [`units`](#units)
- [`finest`](#finest)
- [`rounded`](#rounded)
- [`is_decimal`](#is_decimal)
- [`after`](#after)
- [`number`](#number)
- [`places`](#places-1)
- [`of`](#of)
- [`from_int`](#from_int)
- [`neg`](#neg)
- [`abs`](#abs)
- [`sign`](#sign)
- [`add`](#add)
- [`sub`](#sub)
- [`mul`](#mul)
- [`compare`](#compare)
- [`round`](#round)
- [`div`](#div)
- [`parse`](#parse)
- [`fixed`](#fixed)
- [`format`](#format)
- [`to_int`](#to_int)
- [`to_f64`](#to_f64)
- [`rounded_once`](#rounded_once)
- [`finer`](#finer)
- [`same`](#same)

## Types

### `Places`

```kei
pub type Places = Int where 0 <= self && self <= 1000
```

A number of digits after the point.

### `Decimal`

```kei
pub opaque struct Decimal: Eq + Show(format) + Json(format, of_text) { .. }
```

A decimal number of any size, with at most 1000 digits after the point.
Inside, it is `coef` in units of 0.1 to the power `places`, and `places` is
as low as it can be. `to_str` gives what `format` does, and so does JSON, as
a string: many programs round a JSON number.

### `Rounding`

```kei
pub enum Rounding {
    // to the nearest, and from the middle to the even digit
    HalfEven,
    // to the nearest, and from the middle away from zero
    HalfUp,
    // toward zero
    Down,
    // away from zero
    Up,
    // toward the lower number
    Floor,
    // toward the higher number
    Ceil,
}
```

## Specifications

### `scale`

```kei
pub spec fn scale(x: Decimal) -> Places
```

The digits that x has after the point: 2 for 1.25, and 0 for 3.

### `ten`

```kei
pub opaque spec fn ten(k: Int) -> Int {
    return bigint.power(10, k)
}
```

10 to the power k.

### `units`

```kei
pub opaque spec fn units(x: Decimal, n: Int) -> Int
```

x in units of 0.1 to the power n, for n from `scale(x)` on.

### `finest`

```kei
pub spec fn finest(a: Decimal, b: Decimal) -> Int {
    return if scale(a) > scale(b) { scale(a) } else { scale(b) }
}
```

The places that both a and b fit in.

### `rounded`

```kei
pub spec fn rounded(n: Int, d: Int, q: Int, by: Rounding) -> Bool {
    return if d > 0 { leaves(n, d, q, n - q * d, by) } else { leaves(-n, -d, q, -n - q * (-d), by) }
}
```

Whether q is what rounding n / d by `by` gives. Exactly one q is.

### `is_decimal`

```kei
pub spec fn is_decimal(s: Str) -> Bool {
    return written(s, point_from(s, 0))
}
```

Whether s is a decimal number with at most 1000 digits after the point.

### `after`

```kei
pub spec fn after(s: Str) -> Int {
    return if point_from(s, 0) < len(s) { len(s) - point_from(s, 0) - 1 } else { 0 }
}
```

The digits that s has after the point: 2 for `1.50`.

### `number`

```kei
pub spec fn number(s: Str) -> Int {
    return if start(s) == 1 { -without_point(s, point_from(s, 0)) } else { without_point(s, point_from(s, 0)) }
}
```

The number that s says when its point is left out: -150 for `-1.50`.

## Functions

### `places`

```kei
pub fn places(x: Decimal) -> Places
    ensures result == scale(x)
```

`scale` for use in code.

### `of`

```kei
pub fn of(n: Int, digits: Int) -> Decimal
    requires 0 <= digits && digits <= 1000
    ensures scale(result) <= digits && units(result, digits) == n
{
    return make(bigint.from_int(n), digits)
}
```

n units of 0.1 to the power `digits`: `of(125, 2)` is 1.25.

### `from_int`

```kei
pub fn from_int(n: Int) -> Decimal
    ensures scale(result) == 0 && units(result, 0) == n
{
    return make(bigint.from_int(n), 0)
}
```

### `neg`

```kei
pub fn neg(x: Decimal) -> Decimal
    ensures scale(result) == scale(x) && forall n in scale(x)..1001: units(result, n) == -units(x, n)
```

### `abs`

```kei
pub fn abs(x: Decimal) -> Decimal
    ensures scale(result) == scale(x)
    ensures forall n in scale(x)..1001: units(result, n) == (if units(x, n) < 0 { -units(x, n) } else { units(x, n) })
```

### `sign`

```kei
pub fn sign(x: Decimal) -> Int
    ensures -1 <= result && result <= 1
    ensures forall n in scale(x)..1001: (result < 0) == (units(x, n) < 0) && (result > 0) == (units(x, n) > 0)
```

-1, 0 or 1 as x is less than, equal to or greater than zero.

### `add`

```kei
pub fn add(a: Decimal, b: Decimal) -> Decimal
    ensures scale(result) <= finest(a, b)
    ensures forall n in finest(a, b)..1001: units(result, n) == units(a, n) + units(b, n)
```

### `sub`

```kei
pub fn sub(a: Decimal, b: Decimal) -> Decimal
    ensures scale(result) <= finest(a, b)
    ensures forall n in finest(a, b)..1001: units(result, n) == units(a, n) - units(b, n)
{
    return add(a, neg(b))
}
```

### `mul`

```kei
pub fn mul(a: Decimal, b: Decimal) -> Decimal
    requires scale(a) + scale(b) <= 1000
    ensures scale(result) <= scale(a) + scale(b)
    ensures forall i in scale(a)..1001: forall j in scale(b)..1001 - i: units(result, i + j) == units(a, i) * units(b, j)
```

### `compare`

```kei
pub fn compare(a: Decimal, b: Decimal) -> Int
    ensures forall n in finest(a, b)..1001: (result < 0) == (units(a, n) < units(b, n)) && (result > 0) == (units(a, n) > units(b, n))
```

Negative, zero or positive as a is less than, equal to or greater than b.

### `round`

```kei
pub fn round(x: Decimal, digits: Int, by: Rounding) -> Decimal
    requires 0 <= digits && digits <= 1000
    ensures scale(result) <= digits
    ensures forall n in larger_of(scale(x), digits)..1001: rounded(units(x, n), ten(n - digits), units(result, digits), by)
    ensures scale(x) <= digits ==> result == x
```

x with at most `digits` digits after the point.

### `div`

```kei
pub fn div(a: Decimal, b: Decimal, digits: Int, by: Rounding) -> Decimal
    requires 0 <= digits && digits <= 1000 && units(b, scale(b)) != 0
    ensures scale(result) <= digits
    ensures forall n in finest(a, b)..1001: rounded(units(a, n) * ten(digits), units(b, n), units(result, digits), by)
```

a / b with at most `digits` digits after the point.

### `parse`

```kei
pub fn parse(s: Str) -> Result<Decimal, strconv.ParseError>
    ensures match result { Ok(x) => is_decimal(s) && scale(x) <= after(s) && units(x, after(s)) == number(s), Err(_) => !is_decimal(s) }
```

Reads a decimal number. As strict as `strconv.parse_int`: no spaces, no `+`,
no exponent. More than 1000 digits after the point are out of range.

### `fixed`

```kei
pub fn fixed(x: Decimal, digits: Int) -> Str
    requires scale(x) <= digits && digits <= 1000
    ensures is_decimal(result) && after(result) == digits && number(result) == units(x, digits)
```

x with exactly `digits` digits after the point: 1.5 is `1.50` with two.

### `format`

```kei
pub fn format(x: Decimal) -> Str
    ensures is_decimal(result) && after(result) == scale(x) && number(result) == units(x, scale(x))
```

x with as many digits after the point as it needs: `1.5`, `-0.001`, `1200`.

### `to_int`

```kei
pub fn to_int(x: Decimal) -> Option<Int>
    ensures match result {
        Some(n) => scale(x) == 0 && n == units(x, 0),
        None => scale(x) > 0 || units(x, 0) < -9223372036854775808 || units(x, 0) > 9223372036854775807,
    }
```

x as an `Int`, or `None` when it has digits after the point or does not fit.

### `to_f64`

```kei
pub fn to_f64(x: Decimal) -> Option<F64> {
    return match strconv.parse_float(format(x)) {
        Ok(f) => Some(f),
        Err(_) => None,
    }
}
```

The `F64` nearest to x, or `None` when x is too large for one.

## Lemmas

### `rounded_once`

```kei
pub lemma fn rounded_once(n: Int, d: Int, p: Int, q: Int, by: Rounding)
    requires d != 0 && rounded(n, d, p, by) && rounded(n, d, q, by)
    ensures p == q
```

Two numbers that round n / d the same way are the same number.

### `finer`

```kei
pub lemma fn finer(x: Decimal, m: Int, n: Int)
    requires scale(x) <= m && m <= n
    ensures units(x, n) == units(x, m) * ten(n - m)
```

Every ten smaller units make a larger one.

### `same`

```kei
pub lemma fn same(a: Decimal, b: Decimal)
    requires units(a, finest(a, b)) == units(b, finest(a, b))
    ensures a == b
```

Two values that stand for the same number are equal.

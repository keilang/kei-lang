# Package `std/math`

std/math: small, fully verified integer helpers.

## Contents

- [`Nat`](#nat)
- [`euclid`](#euclid)
- [`abs`](#abs)
- [`min`](#min)
- [`max`](#max)
- [`clamp`](#clamp)
- [`checked_add`](#checked_add)
- [`checked_sub`](#checked_sub)
- [`checked_mul`](#checked_mul)
- [`saturating_add`](#saturating_add)
- [`checked_add_f64`](#checked_add_f64)
- [`checked_sub_f64`](#checked_sub_f64)
- [`checked_mul_f64`](#checked_mul_f64)
- [`checked_div_f64`](#checked_div_f64)
- [`gcd`](#gcd)

## Types

### `Nat`

```kei
pub type Nat = Int where self >= 0
```

## Specifications

### `euclid`

```kei
pub spec fn euclid(a: Int, b: Int) -> Int decreases if b > 0 { b } else { 0 } {
    return if b <= 0 { a } else { euclid(b, a % b) }
}
```

Euclid's algorithm, as `gcd` computes it.

## Functions

### `abs`

```kei
pub fn abs(x: Int) -> Int
    requires x != -9223372036854775808
    ensures result >= 0
    ensures result == x || result == -x
```

### `min`

```kei
pub fn min(a: Int, b: Int) -> Int
    ensures result <= a && result <= b
    ensures result == a || result == b
```

### `max`

```kei
pub fn max(a: Int, b: Int) -> Int
    ensures result >= a && result >= b
    ensures result == a || result == b
```

### `clamp`

```kei
pub fn clamp(x: Int, lo: Int, hi: Int) -> Int
    requires lo <= hi
    ensures lo <= result && result <= hi
    ensures (lo <= x && x <= hi) ==> result == x
    ensures x < lo ==> result == lo
    ensures x > hi ==> result == hi
```

### `checked_add`

```kei
pub fn checked_add(a: Int, b: Int) -> Option<Int>
    ensures match result {
        Some(r) => r == a + b,
        None => (b > 0 && a > 9223372036854775807 - b) || (b < 0 && a < -9223372036854775807 - 1 - b),
    }
```

a + b, or None when the sum does not fit in an Int (written so that
the contract itself cannot overflow when tests check it): for adding up
values that come from outside, where a `requires` cannot bound them.

### `checked_sub`

```kei
pub fn checked_sub(a: Int, b: Int) -> Option<Int>
    ensures match result {
        Some(r) => r == a - b,
        None => (b < 0 && a > 9223372036854775807 + b) || (b > 0 && a < -9223372036854775807 - 1 + b),
    }
```

a - b, or None when the difference does not fit in an Int.

### `checked_mul`

```kei
pub fn checked_mul(a: Int, b: Int) -> Option<Int>
    ensures match result {
        Some(r) => r == a * b,
        None => a * b > 9223372036854775807 || a * b < -9223372036854775807 - 1,
    }
```

a * b, or None when the product does not fit in an Int.

### `saturating_add`

```kei
pub fn saturating_add(a: Int, b: Int) -> Int
    ensures b > 0 && a > 9223372036854775807 - b ==> result == 9223372036854775807
    ensures b < 0 && a < -9223372036854775807 - 1 - b ==> result == -9223372036854775807 - 1
    ensures !(b > 0 && a > 9223372036854775807 - b) && !(b < 0 && a < -9223372036854775807 - 1 - b) ==> result == a + b
{
    return match checked_add(a, b) { Some(r) => r, None => if b > 0 { 9223372036854775807 } else { -9223372036854775807 - 1 } }
}
```

a + b, or the nearest Int when the sum does not fit in one: for counters
that nothing bounds, such as the requests a server has answered.

### `checked_add_f64`

```kei
pub fn checked_add_f64(a: F64, b: F64) -> Option<F64>
    ensures match result { Some(r) => r == a + b, None => !(f64_abs(a + b) <= 1.7976931348623157e308) }
{
    return if __finite(a + b) { Some(a + b) } else { None }
}
```

The four operations on floats, or None when the result is too large for an
F64 (or b is 0.0 in a division): for values that come from outside, where a
`requires` cannot bound them.

### `checked_sub_f64`

```kei
pub fn checked_sub_f64(a: F64, b: F64) -> Option<F64>
    ensures match result { Some(r) => r == a - b, None => !(f64_abs(a - b) <= 1.7976931348623157e308) }
{
    return if __finite(a - b) { Some(a - b) } else { None }
}
```

### `checked_mul_f64`

```kei
pub fn checked_mul_f64(a: F64, b: F64) -> Option<F64>
    ensures match result { Some(r) => r == a * b, None => !(f64_abs(a * b) <= 1.7976931348623157e308) }
{
    return if __finite(a * b) { Some(a * b) } else { None }
}
```

### `checked_div_f64`

```kei
pub fn checked_div_f64(a: F64, b: F64) -> Option<F64>
    ensures match result { Some(r) => b != 0.0 && r == a / b, None => b == 0.0 || !(f64_abs(a / b) <= 1.7976931348623157e308) }
```

### `gcd`

```kei
pub fn gcd(a: Int, b: Int) -> Int
    requires a >= 0 && b >= 0
    ensures result >= 0 && result == euclid(a, b)
```

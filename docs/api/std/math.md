# Package `std/math`

std/math: small, fully verified integer helpers.

## Contents

- [`Nat`](#nat)
- [`abs`](#abs)
- [`min`](#min)
- [`max`](#max)
- [`clamp`](#clamp)
- [`gcd`](#gcd)

## Types

### `Nat`

```kei
pub type Nat = Int where self >= 0
```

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
```

### `gcd`

```kei
pub fn gcd(a: Int, b: Int) -> Int
    requires a >= 0 && b >= 0
    ensures result >= 0
```

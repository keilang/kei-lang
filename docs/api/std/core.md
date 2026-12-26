# Package `std/core`

std/core: optional values, results and fixed-width integers.

`Option`, `Result` and their variants (`Some`, `None`, `Ok`, `Err`), and
the fixed-width integer types `Byte`, `U16`, `U32`, `I32` and `U64`, can be used
in every package without an import. The functions below need
`import "std/core"` (`core.unwrap_or(o, 0)`).

A function that can fail returns `Result<T, E>`; inside a function that
returns `Result<U, E>`, `e?` takes the value out of `Ok` and returns the
`Err` unchanged. With `Option`, `e?` returns `None`.

## Contents

- [`Byte`](#byte)
- [`U16`](#u16)
- [`U32`](#u32)
- [`I32`](#i32)
- [`U64`](#u64)
- [`Option`](#option)
- [`Result`](#result)
- [`unwrap_or`](#unwrap_or)
- [`ok_or`](#ok_or)
- [`map_err`](#map_err)
- [`ok`](#ok)
- [`some_or`](#some_or)

## Types

### `Byte`

```kei
pub type Byte = Int where 0 <= self && self < 256
```

Fixed-width integers (ADR 0017). They are `Int` values with a range, so
arithmetic never wraps silently: `+ - *` give an `Int`, and storing the
result back requires proving that it fits. Wrapping is explicit (`wrap_u32(x)`,
`wrapping_add(a, b)`); bit operations (`bit_and`, `bit_or`, `bit_xor`,
`bit_not`, `shl`, `shr`, `rotl`, `rotr`) take `Byte`, `U16` or `U32`.

### `U16`

```kei
pub type U16 = Int where 0 <= self && self < 65536
```

### `U32`

```kei
pub type U32 = Int where 0 <= self && self < 4294967296
```

### `I32`

```kei
pub type I32 = Int where -2147483648 <= self && self < 2147483648
```

### `U64`

```kei
pub type U64 = Int where true
```

A 64-bit unsigned value, kept as its bit pattern (values >= 2^63 are
stored as negative `Int`s). The declaration only says that it is stored
like an `Int`: the type checker treats `U64` as a base type of its own, never
as an `Int`. Convert with `u64_from` and `u64_to_int`, compare with
`<`, `<=`, `>`, `>=` and `==` (unsigned), and compute with the wrapping and bit
operations (ADR 0030).

### `Option`

```kei
pub enum Option<T>: Ord + Show { None, Some(T) }
```

`None` comes before every `Some`, and `Some` values are ordered by their
contents, when the contents have an order. Both show as written
(`to_str(Some(3))` is "Some(3)") when the contents have `Show`.

### `Result`

```kei
pub enum Result<T, E>: Show { Ok(T), Err(E) }
```

## Functions

### `unwrap_or`

```kei
pub fn unwrap_or<T>(o: Option<T>, d: T) -> T {
    return match o {
        Some(x) => x,
        None => d,
    }
}
```

The value inside `Some`, or d.

### `ok_or`

```kei
pub fn ok_or<T, E>(r: Result<T, E>, d: T) -> T {
    return match r {
        Ok(x) => x,
        Err(e) => d,
    }
}
```

The value inside `Ok`, or d.

### `map_err`

```kei
pub fn map_err<T, E, F>(r: Result<T, E>, f: fn(E) -> F) -> Result<T, F>
    requires match r { Ok(_) => true, Err(e) => pre(f, e) }
    ensures match result {
        Ok(x) => match r { Ok(y) => x == y, Err(_) => false },
        Err(x) => match r { Ok(_) => false, Err(e) => x == f(e) },
    }
{
    return match r {
        Ok(x) => Ok(x),
        Err(e) => Err(f(e)),
    }
}
```

The same `Ok`, or `Err` with what f makes of the error: for `?` in a function
whose errors have another type, and to say more in one.

### `ok`

```kei
pub fn ok<T, E>(r: Result<T, E>) -> Option<T>
    ensures (r is Ok) == (result is Some)
{
    return match r {
        Ok(x) => Some(x),
        Err(e) => None,
    }
}
```

`Some` with the value of `Ok`; `None` for `Err`.

### `some_or`

```kei
pub fn some_or<T, E>(o: Option<T>, e: E) -> Result<T, E>
    ensures (o is Some) == (result is Ok)
{
    return match o {
        Some(x) => Ok(x),
        None => Err(e),
    }
}
```

`Ok` with the value of `Some`; `Err(e)` for `None`.

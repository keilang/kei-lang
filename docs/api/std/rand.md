# Package `std/rand`

std/rand: random numbers from the operating system's cryptographically
secure generator. Every function needs the `Rand` capability, so code that
can be nondeterministic shows it in its signature.

There is no global seeded generator: a value that must be unpredictable
(a token, a key, a nonce) cannot come from a weak source by mistake.
If the operating system's generator fails, the program stops rather than
continuing with predictable numbers.

## Contents

- [`bytes`](#bytes)
- [`below`](#below)
- [`range`](#range)
- [`shuffle`](#shuffle)

## Functions

### `bytes`

```kei
pub fn bytes(rng: Rand, n: Int) -> Str
    requires 0 <= n && n <= 1048576
    ensures len(result) == n
{
    return rand_bytes(rng, n)
}
```

n random bytes.

### `below`

```kei
pub fn below(rng: Rand, n: Int) -> Int
    requires 1 <= n && n <= 72057594037927936
    ensures 0 <= result && result < n
```

A uniformly distributed integer in 0..n (0 <= result < n). Rejection
sampling keeps every value exactly equally likely.

### `range`

```kei
pub fn range(rng: Rand, lo: Int, hi: Int) -> Int
    requires lo < hi && hi - lo <= 72057594037927936
    ensures lo <= result && result < hi
{
    return lo + below(rng, hi - lo)
}
```

A uniformly distributed integer in lo..hi (lo <= result < hi).

### `shuffle`

```kei
pub fn shuffle<T>(rng: Rand, xs: [T]) -> [T]
    requires len(xs) <= 72057594037927936
    ensures len(result) == len(xs)
```

The elements of xs in a uniformly random order (Fisher-Yates).

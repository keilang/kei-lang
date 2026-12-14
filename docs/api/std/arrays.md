# Package `std/arrays`

std/arrays: verified helpers for arrays.

## Contents

- [`sorted`](#sorted)
- [`contains_spec`](#contains_spec)
- [`count_where`](#count_where)
- [`folded`](#folded)
- [`contains`](#contains)
- [`index_of`](#index_of)
- [`fill`](#fill)
- [`map`](#map)
- [`any`](#any)
- [`all`](#all)
- [`filter`](#filter)
- [`fold`](#fold)
- [`slice`](#slice)
- [`concat`](#concat)
- [`par_map`](#par_map)

## Specifications

### `sorted`

```kei
pub spec fn sorted(xs: [Int]) -> Bool {
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}
```

### `contains_spec`

```kei
pub spec fn contains_spec(xs: [Int], x: Int) -> Bool {
    return exists i in 0..len(xs): xs[i] == x
}
```

### `count_where`

```kei
pub spec fn count_where<T>(xs: [T], n: Int, p: fn(T) -> Bool) -> Int
    decreases n
{
    return if n <= 0 || n > len(xs) { 0 } else if p(xs[n - 1]) { count_where(xs, n - 1, p) + 1 } else { count_where(xs, n - 1, p) }
}
```

The number of the first n elements for which p is true.

### `folded`

```kei
pub spec fn folded<T, A>(xs: [T], n: Int, init: A, f: fn(A, T) -> A) -> A
    decreases n
{
    return if n <= 0 || n > len(xs) { init } else { f(folded(xs, n - 1, init, f), xs[n - 1]) }
}
```

init combined with the first n elements from the left: f(...f(f(init, xs[0]), xs[1])..., xs[n - 1]).

## Functions

### `contains`

```kei
pub fn contains(xs: [Int], x: Int) -> Bool
    ensures result == contains_spec(xs, x)
```

### `index_of`

```kei
pub fn index_of(xs: [Int], x: Int) -> Int
    ensures -1 <= result && result < len(xs)
    ensures result >= 0 ==> xs[result] == x
    ensures result == -1 ==> (forall j in 0..len(xs): xs[j] != x)
```

### `fill`

```kei
pub fn fill(n: Int, v: Int) -> [Int]
    requires 0 <= n && n <= 100000000
    ensures len(result) == n
    ensures forall i in 0..n: result[i] == v
{
    return array(n, v)
}
```

### `map`

```kei
pub fn map<T, U>(xs: [T], f: fn(T) -> U) -> [U]
    requires forall i in 0..len(xs): pre(f, xs[i])
    ensures len(result) == len(xs)
    ensures forall i in 0..len(xs): result[i] == f(xs[i])
```

f applied to every element.

### `any`

```kei
pub fn any<T>(xs: [T], p: fn(T) -> Bool) -> Bool
    requires forall i in 0..len(xs): pre(p, xs[i])
    ensures result == (exists i in 0..len(xs): p(xs[i]))
```

Is p true for some element?

### `all`

```kei
pub fn all<T>(xs: [T], p: fn(T) -> Bool) -> Bool
    requires forall i in 0..len(xs): pre(p, xs[i])
    ensures result == (forall i in 0..len(xs): p(xs[i]))
```

Is p true for every element?

### `filter`

```kei
pub fn filter<T>(xs: [T], keep: fn(T) -> Bool) -> [T]
    requires forall i in 0..len(xs): pre(keep, xs[i])
    ensures len(result) == count_where(xs, len(xs), keep)
    ensures forall i in 0..len(result): keep(result[i])
```

The elements for which keep is true, in order.

### `fold`

```kei
pub fn fold<T, A>(xs: [T], init: A, f: fn(A, T) -> A) -> A
    requires forall i in 0..len(xs): pre(f, folded(xs, i, init, f), xs[i])
    ensures result == folded(xs, len(xs), init, f)
```

Every element combined into an accumulator, from the left.

### `slice`

```kei
pub fn slice<T>(xs: [T], lo: Int, hi: Int) -> [T]
    requires 0 <= lo && lo <= hi && hi <= len(xs)
    ensures len(result) == hi - lo
    ensures forall i in 0..hi - lo: result[i] == xs[lo + i]
```

The elements of xs from index lo up to (not including) hi.

### `concat`

```kei
pub fn concat<T>(xs: [T], ys: [T]) -> [T]
    ensures len(result) == len(xs) + len(ys)
    ensures forall i in 0..len(xs): result[i] == xs[i]
    ensures forall i in 0..len(ys): result[len(xs) + i] == ys[i]
```

The elements of xs followed by those of ys.

### `par_map`

```kei
pub fn par_map<T, U>(xs: [T], f: fn(T) -> U, grain: Int) -> [U]
    requires grain >= 1
    requires forall i in 0..len(xs): pre(f, xs[i])
    ensures len(result) == len(xs)
    ensures forall i in 0..len(xs): result[i] == f(xs[i])
    decreases len(xs)
```

map with the work split across threads (roadmap C1): while xs is longer
than `grain`, its first half runs as a task and the second half here.
The result is the same as map's.

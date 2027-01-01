# Package `std/arrays`

std/arrays: verified helpers for arrays.

## Contents

- [`sorted`](#sorted)
- [`contains_spec`](#contains_spec)
- [`count_where`](#count_where)
- [`folded`](#folded)
- [`sum_of`](#sum_of)
- [`sum_to`](#sum_to)
- [`occurrences`](#occurrences)
- [`is_permutation`](#is_permutation)
- [`sorted_by`](#sorted_by)
- [`contains`](#contains)
- [`index_of`](#index_of)
- [`max`](#max)
- [`min`](#min)
- [`binary_search`](#binary_search)
- [`reverse`](#reverse)
- [`fill`](#fill)
- [`map`](#map)
- [`any`](#any)
- [`all`](#all)
- [`filter`](#filter)
- [`fold`](#fold)
- [`pop`](#pop)
- [`truncate`](#truncate)
- [`insert`](#insert)
- [`remove`](#remove)
- [`slice`](#slice)
- [`concat`](#concat)
- [`par_map`](#par_map)
- [`sort`](#sort)
- [`sort_by_key`](#sort_by_key)
- [`sum_same`](#sum_same)
- [`sum_push`](#sum_push)
- [`sum_set`](#sum_set)
- [`sum_between`](#sum_between)
- [`sum_to_with`](#sum_to_with)

## Specifications

### `sorted`

```kei
pub spec fn sorted<T: Ord>(xs: [T]) -> Bool {
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}
```

Are the elements in order? (`T: Ord`, ADR 0052)

### `contains_spec`

```kei
pub spec fn contains_spec<T>(xs: [T], x: T) -> Bool {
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

### `sum_of`

```kei
pub spec fn sum_of<T>(xs: [T], n: Int, value: fn(T) -> Int) -> Int
    decreases if n > 0 { n } else { 0 }
{
    return if n <= 0 || n > len(xs) { 0 } else { sum_of(xs, n - 1, value) + value(xs[n - 1]) }
}
```

The sum of value(x) for the first n elements of xs: what a `where` says of a
total. The lemmas below say how it changes with the array.

### `sum_to`

```kei
pub spec fn sum_to(xs: [Int], n: Int) -> Int
    decreases n
{
    return if n <= 0 || n > len(xs) { 0 } else { sum_to(xs, n - 1) + xs[n - 1] }
}
```

The sum of the first n elements.

### `occurrences`

```kei
pub spec fn occurrences<T>(xs: [T], x: T, n: Int) -> Int
    decreases n
{
    return if n <= 0 || n > len(xs) { 0 } else if xs[n - 1] == x { occurrences(xs, x, n - 1) + 1 } else { occurrences(xs, x, n - 1) }
}
```

The number of times x occurs among the first n elements.

### `is_permutation`

```kei
pub opaque spec fn is_permutation<T>(ys: [T], xs: [T]) -> Bool {
    return len(ys) == len(xs) && (forall k in 0..len(xs): occurrences(ys, xs[k], len(ys)) == occurrences(xs, xs[k], len(xs)))
}
```

ys holds the elements of xs, each as many times, in some order. (Every
element of xs occurs in ys as often as in xs, and the lengths are
equal, which leaves no room for anything else.) Opaque: a function that
needs the definition writes `reveal is_permutation`.

### `sorted_by`

```kei
pub spec fn sorted_by<T, K: Ord>(xs: [T], key: fn(T) -> K) -> Bool {
    return forall i in 0..len(xs): forall j in i..len(xs): key(xs[i]) <= key(xs[j])
}
```

Are the elements in the order of their keys?

## Functions

### `contains`

```kei
pub fn contains<T: Eq>(xs: [T], x: T) -> Bool
    ensures result == contains_spec(xs, x)
{
    return index_of(xs, x) is Some
}
```

### `index_of`

```kei
pub fn index_of<T: Eq>(xs: [T], x: T) -> Option<Int>
    ensures match result {
        Some(i) => 0 <= i && i < len(xs) && xs[i] == x && (forall j in 0..i: xs[j] != x),
        None => forall j in 0..len(xs): xs[j] != x,
    }
```

The first place of x in xs.

### `max`

```kei
pub fn max<T: Ord>(xs: [T]) -> Option<T>
    ensures match result {
        Some(m) => contains_spec(xs, m) && (forall i in 0..len(xs): xs[i] <= m),
        None => len(xs) == 0,
    }
```

The largest element, or None when there is none.

### `min`

```kei
pub fn min<T: Ord>(xs: [T]) -> Option<T>
    ensures match result {
        Some(m) => contains_spec(xs, m) && (forall i in 0..len(xs): m <= xs[i]),
        None => len(xs) == 0,
    }
```

The smallest element, or None when there is none.

### `binary_search`

```kei
pub fn binary_search<T: Ord>(xs: [T], x: T) -> Option<Int>
    requires sorted(xs)
    ensures match result {
        Some(i) => 0 <= i && i < len(xs) && xs[i] == x,
        None => !contains_spec(xs, x),
    }
```

A place of x in xs, whose elements are in order, in a number of steps that
grows with the logarithm of the length.

### `reverse`

```kei
pub fn reverse<T>(xs: [T]) -> [T]
    ensures len(result) == len(xs)
    ensures forall i in 0..len(xs): result[i] == xs[len(xs) - 1 - i]
```

The elements from the last to the first.

### `fill`

```kei
pub fn fill<T>(n: Int, v: T) -> [T]
    requires 0 <= n && n <= 100000000
    ensures len(result) == n
    ensures forall i in 0..n: result[i] == v
{
    return array(n, v)
}
```

n times v.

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

### `pop`

```kei
pub fn pop<T>(inout xs: [T]) -> T
    requires len(xs) > 0
    ensures len(xs) == len(old(xs)) - 1
    ensures result == old(xs)[len(xs)]
    ensures forall i in 0..len(xs): xs[i] == old(xs)[i]
```

Removes the last element of xs and returns it. In place, so a stack costs
O(1) a step, unless xs shares its elements with a copy.

### `truncate`

```kei
pub fn truncate<T>(inout xs: [T], n: Int)
    requires 0 <= n && n <= len(xs)
    ensures len(xs) == n
    ensures forall i in 0..n: xs[i] == old(xs)[i]
```

Keeps the first n elements of xs and drops the others, in place.

### `insert`

```kei
pub fn insert<T>(inout xs: [T], i: Int, x: T)
    requires 0 <= i && i <= len(xs)
    ensures len(xs) == len(old(xs)) + 1
    ensures xs[i] == x
    ensures forall j in 0..i: xs[j] == old(xs)[j]
    ensures forall j in i + 1..len(xs): xs[j] == old(xs)[j - 1]
```

Puts x in front of xs[i], or at the end when i is len(xs).

### `remove`

```kei
pub fn remove<T>(inout xs: [T], i: Int) -> T
    requires 0 <= i && i < len(xs)
    ensures len(xs) == len(old(xs)) - 1
    ensures result == old(xs)[i]
    ensures forall j in 0..i: xs[j] == old(xs)[j]
    ensures forall j in i..len(xs): xs[j] == old(xs)[j + 1]
```

Takes xs[i] out; what follows it moves up.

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

### `sort`

```kei
pub fn sort<T: Ord>(xs: [T]) -> [T]
    ensures len(result) == len(xs)
    ensures sorted(result)
    ensures is_permutation(result, xs)
{
    return sort_by_key(xs, fn(x: T) -> T { return x })
}
```

The elements in order. (Merge sort: equal elements keep their order, though
the contract does not promise it.)

### `sort_by_key`

```kei
pub fn sort_by_key<T, K: Ord>(xs: [T], key: fn(T) -> K) -> [T]
    requires forall i in 0..len(xs): pre(key, xs[i])
    ensures len(result) == len(xs)
    ensures sorted_by(result, key)
    ensures is_permutation(result, xs)
```

The elements in the order of their keys, for an order other than the
type's own: `sort_by_key(people, fn(p: Person) -> Int { return p.age })`.
Several keys are one key of a struct type that declares `Ord`. (Merge sort:
`key` is called many times for each element, and elements with equal keys
keep their order, though the contract does not promise it.)

## Lemmas

### `sum_same`

```kei
pub lemma fn sum_same<T>(xs: [T], ys: [T], n: Int, value: fn(T) -> Int)
    requires 0 <= n && n <= len(xs) && n <= len(ys) && forall i in 0..n: xs[i] == ys[i]
    ensures sum_of(xs, n, value) == sum_of(ys, n, value)
    decreases n
```

Arrays that start with the same n elements have the same sum of them.

### `sum_push`

```kei
pub lemma fn sum_push<T>(xs: [T], x: T, value: fn(T) -> Int)
    ensures sum_of(push(xs, x), len(xs) + 1, value) == sum_of(xs, len(xs), value) + value(x)
```

One more element adds its value.

### `sum_set`

```kei
pub lemma fn sum_set<T>(xs: [T], i: Int, x: T, value: fn(T) -> Int)
    requires 0 <= i && i < len(xs)
    ensures sum_of(xs with { [i] = x }, len(xs), value) == sum_of(xs, len(xs), value) - value(xs[i]) + value(x)
```

Another element in place i takes the old value away and adds its own.

### `sum_between`

```kei
pub lemma fn sum_between<T>(xs: [T], n: Int, lo: Int, hi: Int, value: fn(T) -> Int)
    requires 0 <= n && n <= len(xs) && forall i in 0..n: lo <= value(xs[i]) && value(xs[i]) <= hi
    ensures n * lo <= sum_of(xs, n, value) && sum_of(xs, n, value) <= n * hi
    decreases n
```

Values between lo and hi have a sum between n * lo and n * hi.

### `sum_to_with`

```kei
pub lemma fn sum_to_with(xs: [Int], i: Int, v: Int, n: Int)
    requires 0 <= i && i < len(xs) && 0 <= n && n <= len(xs)
    ensures sum_to(xs with { [i] = v }, n) == (if i < n { sum_to(xs, n) + v - xs[i] } else { sum_to(xs, n) })
    decreases n
```

Replacing the element at i by v changes the sum of a prefix that holds
it by v - xs[i], and leaves the sum of a shorter prefix as it was.

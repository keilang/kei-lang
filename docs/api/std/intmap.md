# Package `std/intmap`

std/intmap: a hash map from Int keys to values, and a set of Int, written
in Kei and proved.

A `Map<V>` keeps its entries in dense arrays in insertion order
(`key_at`, `value_at` walk them by position) and finds them through an
open addressing index. `remove` moves the last entry into the hole, so it
changes the position of one entry. A `Set` is a `Map<Bool>` behind
functions named `set_*`.

What makes a `Map` one is the `where` of its type: every map satisfies it, so
neither a contract nor a loop has to say so. Build maps with `new()`, and
change them only through this package.

## Contents

- [`Map`](#map)
- [`Entry`](#entry)
- [`Set`](#set)
- [`ihash`](#ihash)
- [`has`](#has)
- [`set_holds`](#set_holds)
- [`int_hash`](#int_hash)
- [`new`](#new)
- [`size`](#size)
- [`key_at`](#key_at)
- [`value_at`](#value_at)
- [`keys`](#keys)
- [`values`](#values)
- [`entries`](#entries)
- [`contains`](#contains)
- [`get`](#get)
- [`get_or`](#get_or)
- [`put`](#put)
- [`remove`](#remove)
- [`new_set`](#new_set)
- [`set_size`](#set_size)
- [`set_has`](#set_has)
- [`set_add`](#set_add)
- [`set_remove`](#set_remove)
- [`set_at`](#set_at)
- [`set_items`](#set_items)
- [`keys_differ`](#keys_differ)

## Types

### `Map`

```kei
pub opaque struct Map<V> { .. }
```

### `Entry`

```kei
pub struct Entry<V> {
    key: Int,
    value: V,
}
```

A key of a map and its value.

### `Set`

```kei
pub opaque struct Set { .. }
```

## Specifications

### `ihash`

```kei
pub spec fn ihash(k: Int) -> Int {
    return home(home(home(k, 2147483647) + 2147483647, 2147483647) * 48271, 2147483647)
}
```

The home slot of hash h in an index of c slots: h % c. It is written as
a recursive spec fn so that the verifier keeps it as a function inside
quantifiers instead of expanding the division.
The hash of a key, `(k mod P) * 48271 mod P`, written with `home` so that
the remainders are not unfolded inside the invariant's quantifiers.

### `has`

```kei
pub spec fn has<V>(m: Map<V>, k: Int) -> Bool {
    return exists e in 0..size(m): key_at(m, e) == k
}
```

k is a key of m.

### `set_holds`

```kei
pub spec fn set_holds(s: Set, k: Int) -> Bool {
    return exists e in 0..set_size(s): set_at(s, e) == k
}
```

k is in s.

## Functions

### `int_hash`

```kei
pub fn int_hash(k: Int) -> Int
    ensures 0 <= result && result < 2147483647
    ensures result == ihash(k)
{
    return (k % 2147483647 + 2147483647) % 2147483647 * 48271 % 2147483647
}
```

The hash of k: a value in 0..2147483647 that spreads nearby keys apart.

### `new`

```kei
pub fn new<V>() -> Map<V>
    ensures size(result) == 0
```

An empty map.

### `size`

```kei
pub fn size<V>(m: Map<V>) -> Int
    ensures 0 <= result
```

The number of entries.

### `key_at`

```kei
pub fn key_at<V>(m: Map<V>, i: Int) -> Int
    requires 0 <= i && i < size(m)
```

The key of entry i (0 <= i < size(m)), in insertion order until a `remove`.

### `value_at`

```kei
pub fn value_at<V>(m: Map<V>, i: Int) -> V
    requires 0 <= i && i < size(m)
```

The value of entry i (0 <= i < size(m)).

### `keys`

```kei
pub fn keys<V>(m: Map<V>) -> [Int]
    ensures len(result) == size(m)
    ensures forall i in 0..size(m): result[i] == key_at(m, i)
```

The keys in insertion order until a `remove`, for `for k in keys(m)`
or to be sorted.

### `values`

```kei
pub fn values<V>(m: Map<V>) -> [V]
    ensures len(result) == size(m)
    ensures forall i in 0..size(m): result[i] == value_at(m, i)
```

The values in insertion order until a `remove`, for `for v in values(m)`
or to be sorted.

### `entries`

```kei
pub fn entries<V>(m: Map<V>) -> [Entry<V>]
    ensures len(result) == size(m)
    ensures forall i in 0..size(m): result[i].key == key_at(m, i) && result[i].value == value_at(m, i)
```

The entries in insertion order until a `remove`, for `for e in entries(m)`
or to be sorted by key or value.

### `contains`

```kei
pub fn contains<V>(m: Map<V>, k: Int) -> Bool
    ensures result == has(m, k)
```

k is a key of m.

### `get`

```kei
pub fn get<V>(m: Map<V>, k: Int) -> Option<V>
    ensures match result { Some(v) => exists e in 0..size(m): key_at(m, e) == k && value_at(m, e) == v, None => !has(m, k) }
```

The value for k, or None.

### `get_or`

```kei
pub fn get_or<V>(m: Map<V>, k: Int, d: V) -> V
    ensures has(m, k) ==> exists e in 0..size(m): key_at(m, e) == k && value_at(m, e) == result
    ensures !has(m, k) ==> result == d
{
    return match get(m, k) { Some(v) => v, None => d }
}
```

The value of k, or d when m does not have k.

### `put`

```kei
pub fn put<V>(inout m: Map<V>, k: Int, v: V)
    ensures has(m, k)
    ensures (size(m) == size(old(m))) == has(old(m), k)
    ensures size(m) == size(old(m)) || (size(m) == size(old(m)) + 1 && key_at(m, size(old(m))) == k && value_at(m, size(old(m))) == v)
    ensures forall f in 0..size(old(m)): key_at(m, f) == key_at(old(m), f) && (value_at(m, f) == value_at(old(m), f) || (key_at(m, f) == k && value_at(m, f) == v))
    ensures forall f in 0..size(m): key_at(m, f) == k ==> value_at(m, f) == v
```

Set or add the value for k.

### `remove`

```kei
pub fn remove<V>(inout m: Map<V>, k: Int) -> Bool
    ensures !has(m, k)
    ensures result == has(old(m), k)
    ensures result ==> size(m) == size(old(m)) - 1
    ensures !result ==> size(m) == size(old(m))
    ensures forall f in 0..size(m): (key_at(m, f) == key_at(old(m), f) && value_at(m, f) == value_at(old(m), f)) || (key_at(old(m), f) == k && key_at(m, f) == key_at(old(m), size(m)) && value_at(m, f) == value_at(old(m), size(m)))
```

Remove k. The last entry moves into its place. Returns whether k was a key.

### `new_set`

```kei
pub fn new_set() -> Set
    ensures set_size(result) == 0
```

An empty set.

### `set_size`

```kei
pub fn set_size(s: Set) -> Int
    ensures 0 <= result
```

The number of elements.

### `set_has`

```kei
pub fn set_has(s: Set, k: Int) -> Bool
    ensures result == set_holds(s, k)
```

Is k in s?

### `set_add`

```kei
pub fn set_add(inout s: Set, k: Int) -> Bool
    ensures set_holds(s, k)
    ensures result == !set_holds(old(s), k)
    ensures forall f in 0..set_size(old(s)): set_at(s, f) == set_at(old(s), f)
```

Add k. Returns whether it was new.

### `set_remove`

```kei
pub fn set_remove(inout s: Set, k: Int) -> Bool
    ensures !set_holds(s, k)
    ensures result == set_holds(old(s), k)
```

Remove k. Returns whether it was in s.

### `set_at`

```kei
pub fn set_at(s: Set, i: Int) -> Int
    requires 0 <= i && i < set_size(s)
```

Element i (0 <= i < set_size(s)), in insertion order until a `remove`.

### `set_items`

```kei
pub fn set_items(s: Set) -> [Int]
    ensures len(result) == set_size(s)
    ensures forall i in 0..set_size(s): result[i] == set_at(s, i)
```

The elements in insertion order until a `remove`, for `for x in set_items(s)`
or to be sorted.

## Lemmas

### `keys_differ`

```kei
pub lemma fn keys_differ<V>(m: Map<V>)
    ensures forall a in 0..size(m): forall b in 0..size(m): a != b ==> key_at(m, a) != key_at(m, b)
```

No key is in a map twice.

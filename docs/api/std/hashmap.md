# Package `std/hashmap`

std/hashmap: a hash map from keys of any type with `Hash` to values, and
a set of such keys, written in Kei and proved.

A `Map<K, V>` keeps its entries in dense arrays in insertion order
(`key_at`, `value_at` walk them by position) and finds them through an
open addressing index over `hash_of(k)`. `remove` moves the last entry
into the hole, so it changes the position of one entry. A `Set<K>` is a
`Map<K, Bool>` behind functions named `set_*`. For `Str` and `Int` keys,
`std/strmap` and `std/intmap` do the same with a hash they define.

What makes a `Map` one is the `where` of its type: every map satisfies it, so
neither a contract nor a loop has to say so. Build maps with `new()`, and
change them only through this package.

## Contents

- [`Map`](#map)
- [`Entry`](#entry)
- [`Set`](#set)
- [`has`](#has)
- [`set_holds`](#set_holds)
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
pub opaque struct Map<K, V> { .. }
```

### `Entry`

```kei
pub struct Entry<K, V> {
    key: K,
    value: V,
}
```

A key of a map and its value.

### `Set`

```kei
pub opaque struct Set<K> { .. }
```

## Specifications

### `has`

```kei
pub spec fn has<K: Hash, V>(m: Map<K, V>, k: K) -> Bool {
    return exists e in 0..size(m): key_at(m, e) == k
}
```

k is a key of m.

### `set_holds`

```kei
pub spec fn set_holds<K: Hash>(s: Set<K>, k: K) -> Bool {
    return exists e in 0..set_size(s): set_at(s, e) == k
}
```

k is in s.

## Functions

### `new`

```kei
pub fn new<K: Hash, V>() -> Map<K, V>
    ensures size(result) == 0
```

An empty map.

### `size`

```kei
pub fn size<K: Hash, V>(m: Map<K, V>) -> Int
    ensures 0 <= result
```

The number of entries.

### `key_at`

```kei
pub fn key_at<K: Hash, V>(m: Map<K, V>, i: Int) -> K
    requires 0 <= i && i < size(m)
```

The key of entry i (0 <= i < size(m)), in insertion order until a `remove`.

### `value_at`

```kei
pub fn value_at<K: Hash, V>(m: Map<K, V>, i: Int) -> V
    requires 0 <= i && i < size(m)
```

The value of entry i (0 <= i < size(m)).

### `keys`

```kei
pub fn keys<K: Hash, V>(m: Map<K, V>) -> [K]
    ensures len(result) == size(m)
    ensures forall i in 0..size(m): result[i] == key_at(m, i)
```

The keys in insertion order until a `remove`, for `for k in keys(m)`
or to be sorted.

### `values`

```kei
pub fn values<K: Hash, V>(m: Map<K, V>) -> [V]
    ensures len(result) == size(m)
    ensures forall i in 0..size(m): result[i] == value_at(m, i)
```

The values in insertion order until a `remove`, for `for v in values(m)`
or to be sorted.

### `entries`

```kei
pub fn entries<K: Hash, V>(m: Map<K, V>) -> [Entry<K, V>]
    ensures len(result) == size(m)
    ensures forall i in 0..size(m): result[i].key == key_at(m, i) && result[i].value == value_at(m, i)
```

The entries in insertion order until a `remove`, for `for e in entries(m)`
or to be sorted by key or value.

### `contains`

```kei
pub fn contains<K: Hash, V>(m: Map<K, V>, k: K) -> Bool
    ensures result == has(m, k)
```

k is a key of m.

### `get`

```kei
pub fn get<K: Hash, V>(m: Map<K, V>, k: K) -> Option<V>
    ensures match result { Some(v) => exists e in 0..size(m): key_at(m, e) == k && value_at(m, e) == v, None => !has(m, k) }
```

The value for k, or None.

### `get_or`

```kei
pub fn get_or<K: Hash, V>(m: Map<K, V>, k: K, d: V) -> V
    ensures has(m, k) ==> exists e in 0..size(m): key_at(m, e) == k && value_at(m, e) == result
    ensures !has(m, k) ==> result == d
{
    return match get(m, k) { Some(v) => v, None => d }
}
```

The value of k, or d when m does not have k.

### `put`

```kei
pub fn put<K: Hash, V>(inout m: Map<K, V>, k: K, v: V)
    ensures has(m, k)
    ensures (size(m) == size(old(m))) == has(old(m), k)
    ensures size(m) == size(old(m)) || (size(m) == size(old(m)) + 1 && key_at(m, size(old(m))) == k && value_at(m, size(old(m))) == v)
    ensures forall f in 0..size(old(m)): key_at(m, f) == key_at(old(m), f) && (value_at(m, f) == value_at(old(m), f) || (key_at(m, f) == k && value_at(m, f) == v))
    ensures forall f in 0..size(m): key_at(m, f) == k ==> value_at(m, f) == v
```

Set or add the value for k.

### `remove`

```kei
pub fn remove<K: Hash, V>(inout m: Map<K, V>, k: K) -> Bool
    ensures !has(m, k)
    ensures result == has(old(m), k)
    ensures result ==> size(m) == size(old(m)) - 1
    ensures !result ==> size(m) == size(old(m))
    ensures forall f in 0..size(m): (key_at(m, f) == key_at(old(m), f) && value_at(m, f) == value_at(old(m), f)) || (key_at(old(m), f) == k && key_at(m, f) == key_at(old(m), size(m)) && value_at(m, f) == value_at(old(m), size(m)))
```

Remove k. The last entry moves into its place. Returns whether k was a key.

### `new_set`

```kei
pub fn new_set<K: Hash>() -> Set<K>
    ensures set_size(result) == 0
```

An empty set.

### `set_size`

```kei
pub fn set_size<K: Hash>(s: Set<K>) -> Int
    ensures 0 <= result
```

The number of elements.

### `set_has`

```kei
pub fn set_has<K: Hash>(s: Set<K>, k: K) -> Bool
    ensures result == set_holds(s, k)
```

Is k in s?

### `set_add`

```kei
pub fn set_add<K: Hash>(inout s: Set<K>, k: K) -> Bool
    ensures set_holds(s, k)
    ensures result == !set_holds(old(s), k)
    ensures forall f in 0..set_size(old(s)): set_at(s, f) == set_at(old(s), f)
```

Add k. Returns whether it was new.

### `set_remove`

```kei
pub fn set_remove<K: Hash>(inout s: Set<K>, k: K) -> Bool
    ensures !set_holds(s, k)
    ensures result == set_holds(old(s), k)
```

Remove k. Returns whether it was in s.

### `set_at`

```kei
pub fn set_at<K: Hash>(s: Set<K>, i: Int) -> K
    requires 0 <= i && i < set_size(s)
```

Element i (0 <= i < set_size(s)), in insertion order until a `remove`.

### `set_items`

```kei
pub fn set_items<K: Hash>(s: Set<K>) -> [K]
    ensures len(result) == set_size(s)
    ensures forall i in 0..set_size(s): result[i] == set_at(s, i)
```

The elements in insertion order until a `remove`, for `for x in set_items(s)`
or to be sorted.

## Lemmas

### `keys_differ`

```kei
pub lemma fn keys_differ<K: Hash, V>(m: Map<K, V>)
    ensures forall a in 0..size(m): forall b in 0..size(m): a != b ==> key_at(m, a) != key_at(m, b)
```

No key is in a map twice.

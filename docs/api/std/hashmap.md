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
- [`ok`](#ok)
- [`has`](#has)
- [`set_ok`](#set_ok)
- [`set_holds`](#set_holds)
- [`new`](#new)
- [`size`](#size)
- [`key_at`](#key_at)
- [`value_at`](#value_at)
- [`keys`](#keys)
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

## Types

### `Map`

```kei
pub struct Map<K, V> {
    n: Int,
    keys: [K],
    vals: [V],
    hs: [Int],
    hm: [Int],
    pos: [Int],
    slots: [Int],
    cap: Int,
    used: Int,
} where shaped(self) && distinct(self) && hashed(self) && homed(self) && placed(self) && probed(self) && slotted(self)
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
pub struct Set<K> {
    m: Map<K, Bool>,
}
```

## Specifications

### `ok`

```kei
pub spec fn ok<K: Hash, V>(m: Map<K, V>) -> Bool {
    return shaped(m) && distinct(m) && hashed(m) && homed(m) && placed(m) && probed(m) && slotted(m)
}
```

The map's invariant. Entries 0..n are live: their keys are distinct, hs
holds their hashes and hm their home slots (hs[e] % cap), and entry e sits
in slot pos[e], at or after its home slot with no empty slot (-1) in
between. A slot holds an
entry, -1 (empty) or -2 (removed). Entries past n are stale.

### `has`

```kei
pub spec fn has<K: Hash, V>(m: Map<K, V>, k: K) -> Bool {
    return exists e in 0..m.n: m.keys[e] == k
}
```

k is a key of m.

### `set_ok`

```kei
pub spec fn set_ok<K: Hash>(s: Set<K>) -> Bool {
    return ok(s.m)
}
```

### `set_holds`

```kei
pub spec fn set_holds<K: Hash>(s: Set<K>, k: K) -> Bool {
    return has(s.m, k)
}
```

k is in s.

## Functions

### `new`

```kei
pub fn new<K: Hash, V>() -> Map<K, V>
    ensures result.n == 0
{
    return Map { n: 0, keys: [], vals: [], hs: [], hm: [], pos: [], slots: array(8, -1), cap: 8, used: 0 }
}
```

An empty map.

### `size`

```kei
pub fn size<K: Hash, V>(m: Map<K, V>) -> Int
    ensures result == m.n && 0 <= result
{
    return m.n
}
```

The number of entries.

### `key_at`

```kei
pub fn key_at<K: Hash, V>(m: Map<K, V>, i: Int) -> K
    requires 0 <= i && i < m.n
    ensures result == m.keys[i]
{
    return m.keys[i]
}
```

The key of entry i (0 <= i < size(m)), in insertion order.

### `value_at`

```kei
pub fn value_at<K: Hash, V>(m: Map<K, V>, i: Int) -> V
    requires 0 <= i && i < m.n
    ensures result == m.vals[i]
{
    return m.vals[i]
}
```

The value of entry i (0 <= i < size(m)).

### `keys`

```kei
pub fn keys<K: Hash, V>(m: Map<K, V>) -> [K]
    ensures len(result) == m.n
    ensures forall i in 0..m.n: result[i] == m.keys[i]
```

The keys in insertion order, for `for k in keys(m)` or to be sorted.

### `entries`

```kei
pub fn entries<K: Hash, V>(m: Map<K, V>) -> [Entry<K, V>]
    ensures len(result) == m.n
    ensures forall i in 0..m.n: result[i].key == m.keys[i] && result[i].value == m.vals[i]
```

The entries in insertion order, for `for e in entries(m)` or to be sorted
by key or value.

### `contains`

```kei
pub fn contains<K: Hash, V>(m: Map<K, V>, k: K) -> Bool
    ensures result == has(m, k)
```

k is a key of m.

### `get`

```kei
pub fn get<K: Hash, V>(m: Map<K, V>, k: K) -> Option<V>
    ensures match result { Some(v) => exists e in 0..m.n: m.keys[e] == k && m.vals[e] == v, None => !has(m, k) }
```

The value for k, or None.

### `get_or`

```kei
pub fn get_or<K: Hash, V>(m: Map<K, V>, k: K, d: V) -> V
    ensures has(m, k) ==> exists e in 0..m.n: m.keys[e] == k && m.vals[e] == result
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
    ensures (m.n == old(m).n) == has(old(m), k)
    ensures m.n == old(m).n || (m.n == old(m).n + 1 && m.keys[old(m).n] == k && m.vals[old(m).n] == v)
    ensures forall f in 0..old(m).n: m.keys[f] == old(m).keys[f] && (m.vals[f] == old(m).vals[f] || (m.keys[f] == k && m.vals[f] == v))
    ensures forall f in 0..m.n: m.keys[f] == k ==> m.vals[f] == v
```

Set or add the value for k.

### `remove`

```kei
pub fn remove<K: Hash, V>(inout m: Map<K, V>, k: K) -> Bool
    ensures !has(m, k)
    ensures result == has(old(m), k)
    ensures result ==> m.n == old(m).n - 1
    ensures !result ==> m.n == old(m).n
    ensures forall f in 0..m.n: (m.keys[f] == old(m).keys[f] && m.vals[f] == old(m).vals[f]) || (old(m).keys[f] == k && m.keys[f] == old(m).keys[m.n] && m.vals[f] == old(m).vals[m.n])
```

Remove k. The last entry moves into its place. Returns whether k was a key.

### `new_set`

```kei
pub fn new_set<K: Hash>() -> Set<K>
    ensures set_size(result) == 0
{
    return Set { m: new() }
}
```

An empty set.

### `set_size`

```kei
pub fn set_size<K: Hash>(s: Set<K>) -> Int
    ensures result == s.m.n && 0 <= result
{
    return size(s.m)
}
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
    ensures forall f in 0..old(s).m.n: s.m.keys[f] == old(s).m.keys[f]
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
    requires 0 <= i && i < s.m.n
    ensures result == s.m.keys[i]
{
    return key_at(s.m, i)
}
```

Element i (0 <= i < set_size(s)), in insertion order.

### `set_items`

```kei
pub fn set_items<K: Hash>(s: Set<K>) -> [K]
    ensures len(result) == s.m.n
    ensures forall i in 0..s.m.n: result[i] == s.m.keys[i]
{
    return keys(s.m)
}
```

The elements in insertion order, for `for x in set_items(s)` or to be
sorted.

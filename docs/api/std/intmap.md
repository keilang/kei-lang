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
- [`ok`](#ok)
- [`ihash`](#ihash)
- [`has`](#has)
- [`set_ok`](#set_ok)
- [`set_holds`](#set_holds)
- [`int_hash`](#int_hash)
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
pub struct Map<V> {
    n: Int,
    keys: [Int],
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
pub struct Entry<V> {
    key: Int,
    value: V,
}
```

A key of a map and its value.

### `Set`

```kei
pub struct Set {
    m: Map<Bool>,
}
```

## Specifications

### `ok`

```kei
pub spec fn ok<V>(m: Map<V>) -> Bool {
    return shaped(m) && distinct(m) && hashed(m) && homed(m) && placed(m) && probed(m) && slotted(m)
}
```

The map's invariant. Entries 0..n are live: their keys are distinct, hs
holds their hashes and hm their home slots (hs[e] % cap), and entry e sits
in slot pos[e], at or after its home slot with no empty slot (-1) in
between. A slot holds an
entry, -1 (empty) or -2 (removed). Entries past n are stale.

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
    return exists e in 0..m.n: m.keys[e] == k
}
```

k is a key of m.

### `set_ok`

```kei
pub spec fn set_ok(s: Set) -> Bool {
    return ok(s.m)
}
```

### `set_holds`

```kei
pub spec fn set_holds(s: Set, k: Int) -> Bool {
    return has(s.m, k)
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
    ensures result.n == 0
{
    return Map { n: 0, keys: [], vals: [], hs: [], hm: [], pos: [], slots: array(8, -1), cap: 8, used: 0 }
}
```

An empty map.

### `size`

```kei
pub fn size<V>(m: Map<V>) -> Int
    ensures result == m.n && 0 <= result
{
    return m.n
}
```

The number of entries.

### `key_at`

```kei
pub fn key_at<V>(m: Map<V>, i: Int) -> Int
    requires 0 <= i && i < m.n
    ensures result == m.keys[i]
{
    return m.keys[i]
}
```

The key of entry i (0 <= i < size(m)), in insertion order.

### `value_at`

```kei
pub fn value_at<V>(m: Map<V>, i: Int) -> V
    requires 0 <= i && i < m.n
    ensures result == m.vals[i]
{
    return m.vals[i]
}
```

The value of entry i (0 <= i < size(m)).

### `keys`

```kei
pub fn keys<V>(m: Map<V>) -> [Int]
    ensures len(result) == m.n
    ensures forall i in 0..m.n: result[i] == m.keys[i]
```

The keys in insertion order, for `for k in keys(m)` or to be sorted.

### `entries`

```kei
pub fn entries<V>(m: Map<V>) -> [Entry<V>]
    ensures len(result) == m.n
    ensures forall i in 0..m.n: result[i].key == m.keys[i] && result[i].value == m.vals[i]
```

The entries in insertion order, for `for e in entries(m)` or to be sorted
by key or value.

### `contains`

```kei
pub fn contains<V>(m: Map<V>, k: Int) -> Bool
    ensures result == has(m, k)
```

k is a key of m.

### `get`

```kei
pub fn get<V>(m: Map<V>, k: Int) -> Option<V>
    ensures match result { Some(v) => exists e in 0..m.n: m.keys[e] == k && m.vals[e] == v, None => !has(m, k) }
```

The value for k, or None.

### `get_or`

```kei
pub fn get_or<V>(m: Map<V>, k: Int, d: V) -> V
    ensures has(m, k) ==> exists e in 0..m.n: m.keys[e] == k && m.vals[e] == result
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
    ensures (m.n == old(m).n) == has(old(m), k)
    ensures m.n == old(m).n || (m.n == old(m).n + 1 && m.keys[old(m).n] == k && m.vals[old(m).n] == v)
    ensures forall f in 0..old(m).n: m.keys[f] == old(m).keys[f] && (m.vals[f] == old(m).vals[f] || (m.keys[f] == k && m.vals[f] == v))
    ensures forall f in 0..m.n: m.keys[f] == k ==> m.vals[f] == v
```

Set or add the value for k.

### `remove`

```kei
pub fn remove<V>(inout m: Map<V>, k: Int) -> Bool
    ensures !has(m, k)
    ensures result == has(old(m), k)
    ensures result ==> m.n == old(m).n - 1
    ensures !result ==> m.n == old(m).n
    ensures forall f in 0..m.n: (m.keys[f] == old(m).keys[f] && m.vals[f] == old(m).vals[f]) || (old(m).keys[f] == k && m.keys[f] == old(m).keys[m.n] && m.vals[f] == old(m).vals[m.n])
```

Remove k. The last entry moves into its place. Returns whether k was a key.

### `new_set`

```kei
pub fn new_set() -> Set
    ensures set_size(result) == 0
{
    return Set { m: new() }
}
```

An empty set.

### `set_size`

```kei
pub fn set_size(s: Set) -> Int
    ensures result == s.m.n && 0 <= result
{
    return size(s.m)
}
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
    ensures forall f in 0..old(s).m.n: s.m.keys[f] == old(s).m.keys[f]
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
    requires 0 <= i && i < s.m.n
    ensures result == s.m.keys[i]
{
    return key_at(s.m, i)
}
```

Element i (0 <= i < set_size(s)), in insertion order.

### `set_items`

```kei
pub fn set_items(s: Set) -> [Int]
    ensures len(result) == s.m.n
    ensures forall i in 0..s.m.n: result[i] == s.m.keys[i]
{
    return keys(s.m)
}
```

The elements in insertion order, for `for x in set_items(s)` or to be
sorted.

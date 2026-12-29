# Package `std/hash`

std/hash: checksums that find damage, CRC-32 and Adler-32, written in Kei.

They find bytes that changed by accident. Whoever wants to can make other
bytes with the same checksum: against that there is SHA-256 in `std/crypto`.

## Contents

- [`crc32_after`](#crc32_after)
- [`adler32_after`](#adler32_after)
- [`crc32`](#crc32)
- [`crc32_more`](#crc32_more)
- [`adler32`](#adler32)
- [`adler32_more`](#adler32_more)
- [`crc32_joined`](#crc32_joined)
- [`adler32_joined`](#adler32_joined)

## Specifications

### `crc32_after`

```kei
pub opaque spec fn crc32_after(before: U32, s: Str) -> U32 {
    return bit_not(crc_run(bit_not(before), s, len(s)))
}
```

The CRC-32 of bytes with the CRC-32 `before` and then s.

### `adler32_after`

```kei
pub opaque spec fn adler32_after(before: U32, s: Str) -> U32 {
    return adler_high(before, s, len(s)) * 65536 + adler_low(before, s, len(s))
}
```

The Adler-32 of bytes with the Adler-32 `before` and then s.

## Functions

### `crc32`

```kei
pub fn crc32(s: Str) -> U32
    ensures result == crc32_after(0, s)
{
    return crc32_more(0, s)
}
```

### `crc32_more`

```kei
pub fn crc32_more(before: U32, s: Str) -> U32
    ensures result == crc32_after(before, s)
```

The checksum of text that comes in parts: `crc32_more(crc32(a), b)` is
`crc32(a + b)`.

### `adler32`

```kei
pub fn adler32(s: Str) -> U32
    ensures result == adler32_after(1, s)
{
    return adler32_more(1, s)
}
```

### `adler32_more`

```kei
pub fn adler32_more(before: U32, s: Str) -> U32
    ensures result == adler32_after(before, s)
```

The checksum of text that comes in parts, as with `crc32_more`.

## Lemmas

### `crc32_joined`

```kei
pub lemma fn crc32_joined(before: U32, a: Str, b: Str)
    ensures crc32_after(crc32_after(before, a), b) == crc32_after(before, a + b)
```

Two parts, one after the other, have the checksum of the whole.

### `adler32_joined`

```kei
pub lemma fn adler32_joined(before: U32, a: Str, b: Str)
    ensures adler32_after(adler32_after(before, a), b) == adler32_after(before, a + b)
```

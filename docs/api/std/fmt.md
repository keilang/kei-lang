# Package `std/fmt`

std/fmt: laying out text in columns, written in Kei and proved.

Kei has no format strings: build text with `+`, `to_str` and the
functions here, so a value can never be misread as a format directive.

## Contents

- [`pad_left`](#pad_left)
- [`pad_right`](#pad_right)
- [`zero_pad`](#zero_pad)
- [`columns`](#columns)

## Functions

### `pad_left`

```kei
pub fn pad_left(s: Str, width: Int, fill: Int) -> Str
    requires 0 <= fill && fill <= 255
    ensures len(result) == len(s) || (len(s) < width && len(result) == width)
```

s padded on the left with the byte `fill` to at least `width` bytes.

### `pad_right`

```kei
pub fn pad_right(s: Str, width: Int, fill: Int) -> Str
    requires 0 <= fill && fill <= 255
    ensures len(result) == len(s) || (len(s) < width && len(result) == width)
```

s padded on the right with the byte `fill` to at least `width` bytes.

### `zero_pad`

```kei
pub fn zero_pad(n: Int, width: Int) -> Str
```

n in decimal with leading zeros to at least `width` digits (after any `-`).

### `columns`

```kei
pub fn columns(cells: [Str], widths: [Int]) -> Str
```

The cells padded to `widths` (left-aligned) and joined with two spaces;
the last cell is not padded. Missing widths count as 0.

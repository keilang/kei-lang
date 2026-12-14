# Package `std/time`

std/time: clocks, sleeping, and calendar dates in UTC.

Reading a clock or sleeping needs the `Clock` capability. Every quantity
says its unit in its name (`unix_seconds`, `sleep_millis`), so seconds and
milliseconds cannot be mixed up by accident. Dates are proleptic Gregorian
in UTC from 0001-01-01 to 9999-12-31; there are no time zones other than
fixed offsets in `parse`.

## Contents

- [`Date`](#date)
- [`ParseError`](#parseerror)
- [`valid_date`](#valid_date)
- [`min_seconds`](#min_seconds)
- [`max_seconds`](#max_seconds)
- [`unix_seconds`](#unix_seconds)
- [`unix_millis`](#unix_millis)
- [`monotonic_millis`](#monotonic_millis)
- [`sleep_millis`](#sleep_millis)
- [`is_leap`](#is_leap)
- [`days_in`](#days_in)
- [`utc`](#utc)
- [`unix_of`](#unix_of)
- [`weekday`](#weekday)
- [`format`](#format)
- [`parse`](#parse)

## Types

### `Date`

```kei
pub struct Date {
    year: Int,
    month: Int,
    day: Int,
    hour: Int,
    minute: Int,
    second: Int,
}
```

A calendar date and time of day in UTC.

### `ParseError`

```kei
pub struct ParseError {
    at: Int,
    expected: Str,
}
```

Why `parse` rejected a text: what was expected at a byte offset.

## Specifications

### `valid_date`

```kei
pub spec fn valid_date(d: Date) -> Bool {
    return 1 <= d.year && d.year <= 9999 && 1 <= d.month && d.month <= 12 && 1 <= d.day && d.day <= days_in(d.year, d.month)
        && 0 <= d.hour && d.hour < 24 && 0 <= d.minute && d.minute < 60 && 0 <= d.second && d.second < 60
}
```

## Functions

### `min_seconds`

```kei
pub fn min_seconds() -> Int {
    return -62135596800
}
```

The first and last second that dates cover: 0001-01-01T00:00:00Z and
9999-12-31T23:59:59Z, in seconds since 1970-01-01T00:00:00Z.

### `max_seconds`

```kei
pub fn max_seconds() -> Int {
    return 253402300799
}
```

### `unix_seconds`

```kei
pub fn unix_seconds(clk: Clock) -> Int
    ensures min_seconds() <= result && result <= max_seconds()
{
    return floor_div(time_unix_ms(clk), 1000)
}
```

Seconds since 1970-01-01T00:00:00Z on the system's wall clock (it can jump
when the clock is set; use `monotonic_millis` to measure durations).

### `unix_millis`

```kei
pub fn unix_millis(clk: Clock) -> Int
    ensures min_seconds() * 1000 <= result && result <= max_seconds() * 1000 + 999
{
    return time_unix_ms(clk)
}
```

Milliseconds since 1970-01-01T00:00:00Z on the wall clock.

### `monotonic_millis`

```kei
pub fn monotonic_millis(clk: Clock) -> Int
    ensures 0 <= result && result <= 4611686018427387903
{
    return time_mono_ms(clk)
}
```

Milliseconds on a clock that never goes backwards, for measuring how long
something took, and for deadlines. Its zero is arbitrary; it stays below
2^62, so adding a timeout of at most a day cannot overflow.

### `sleep_millis`

```kei
pub fn sleep_millis(clk: Clock, ms: Int)
    requires 0 <= ms && ms <= 86400000
```

Waits for ms milliseconds (at most one day).

### `is_leap`

```kei
pub fn is_leap(year: Int) -> Bool {
    return (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}
```

### `days_in`

```kei
pub fn days_in(year: Int, month: Int) -> Int {
    return if month == 2 { if is_leap(year) { 29 } else { 28 } } else { if month == 4 || month == 6 || month == 9 || month == 11 { 30 } else { 31 } }
}
```

The number of days in a month (1..12) of a year.

### `utc`

```kei
pub fn utc(t: Int) -> Date
    requires min_seconds() <= t && t <= max_seconds()
    ensures 1 <= result.month && result.month <= 12 && 1 <= result.day && result.day <= 31
    ensures 0 <= result.hour && result.hour < 24 && 0 <= result.minute && result.minute < 60 && 0 <= result.second && result.second < 60
```

The date of a time (seconds since 1970-01-01T00:00:00Z), using Howard
Hinnant's civil-from-days algorithm.

### `unix_of`

```kei
pub fn unix_of(d: Date) -> Int
    requires valid_date(d)
    ensures min_seconds() <= result && result <= max_seconds()
```

The time of a date (seconds since 1970-01-01T00:00:00Z), using Howard
Hinnant's days-from-civil algorithm.

### `weekday`

```kei
pub fn weekday(t: Int) -> Int
    requires min_seconds() <= t && t <= max_seconds()
    ensures 0 <= result && result < 7
```

The day of the week of a time: 0 is Sunday, 6 is Saturday.

### `format`

```kei
pub fn format(t: Int) -> Str
    requires min_seconds() <= t && t <= max_seconds()
```

A time in RFC 3339 form in UTC, such as `2026-12-13T15:04:05Z`.

### `parse`

```kei
pub fn parse(s: Str) -> Result<Int, ParseError>
```

Parses an RFC 3339 time such as `2026-12-13T15:04:05Z` or
`2026-12-13T16:04:05.25+01:00` into seconds since 1970-01-01T00:00:00Z.
The `T` and `Z` must be upper case, the offset is required, fractions of a
second are dropped, and leap seconds (`:60`) are rejected.

# Package `std/log`

std/log: what a program tells its operator, one line for each event, with
named values that a tool can search for (roadmap S14, ADR 0136).

    let l = log.new(log.Info, log.Text)
    log.info(io, l, "listening", [log.field("port", p), log.field("host", h)])

    time=2026-12-13T15:04:05.250Z level=info msg=listening port=8080 host=localhost

- The lines go to standard error, so they do not mix with what the program
  prints as its answer.
- Every event is exactly one line, whatever its values hold: a line break
  in a name that a stranger sent cannot start a line of its own.
- A value is anything that declares `Json`. A `Secret` does not, so a key
  or a password cannot be logged.
- A logger is a value. Pass it to the functions that log; there is no
  global one.

## Contents

- [`Output`](#output)
- [`Level`](#level)
- [`Format`](#format)
- [`Field`](#field)
- [`Logger`](#logger)
- [`reserved`](#reserved)
- [`one_line`](#one_line)
- [`new`](#new)
- [`field`](#field-1)
- [`with_fields`](#with_fields)
- [`debug`](#debug)
- [`info`](#info)
- [`warn`](#warn)
- [`error`](#error)
- [`enabled`](#enabled)
- [`line`](#line)

## Types

### `Output`

```kei
pub capability Output = Console + Clock
```

What writing a log needs: standard error and the time.

### `Level`

```kei
pub enum Level: Json {
    // For the people who write the program
    Debug "debug",
    // What the program does
    Info "info",
    // Unexpected, but the program goes on as it should
    Warn "warn",
    // Something was not done
    Error "error",
}
```

How much an event matters. A logger leaves out the events below its level.
`Option<log.Level>` in the arguments of a program (`std/cli`) gives it
`--level debug`.

### `Format`

```kei
pub enum Format: Json {
    // `level=info msg=started port=8080` (logfmt)
    Text "text",
    // `{"level":"info","msg":"started","port":8080}`
    Lines "json",
}
```

How a line is written.

### `Field`

```kei
pub struct Field {
    name: Str,
    value: json.Json,
} where !reserved(self.name)
```

A named value of an event.

### `Logger`

```kei
pub struct Logger {
    level: Level,
    format: Format,
    fields: [Field],
}
```

Which events to write, how, and the values that all of them have.

## Specifications

### `reserved`

```kei
pub spec fn reserved(name: Str) -> Bool {
    return name == "time" || name == "level" || name == "msg"
}
```

The names that every line has.

### `one_line`

```kei
pub spec fn one_line(s: Str) -> Bool {
    return forall i in 0..len(s): s[i] >= 32
}
```

Whether s has no line break and no other control character.

## Functions

### `new`

```kei
pub fn new(level: Level, format: Format) -> Logger {
    return Logger { level: level, format: format, fields: [] }
}
```

### `field`

```kei
pub fn field<T: Json>(name: Str, value: T) -> Field
    requires !reserved(name)
{
    return Field { name: name, value: json.to_json(value) }
}
```

A value to log under a name.

### `with_fields`

```kei
pub fn with_fields(l: Logger, fields: [Field]) -> Logger {
    return Logger { level: l.level, format: l.format, fields: joined(l.fields, fields) }
}
```

The logger l whose events all have these values too, such as the number of
the request that a part of the program works on.

### `debug`

```kei
pub fn debug(out: Output, l: Logger, msg: Str, fields: [Field])
```

### `info`

```kei
pub fn info(out: Output, l: Logger, msg: Str, fields: [Field])
```

### `warn`

```kei
pub fn warn(out: Output, l: Logger, msg: Str, fields: [Field])
```

### `error`

```kei
pub fn error(out: Output, l: Logger, msg: Str, fields: [Field])
```

### `enabled`

```kei
pub fn enabled(l: Logger, level: Level) -> Bool {
    return rank(level) >= rank(l.level)
}
```

Whether l writes the events of a level. Ask before you compute something
only to log it.

### `line`

```kei
pub fn line(l: Logger, millis: Int, level: Level, msg: Str, fields: [Field]) -> Str
    requires time.min_seconds() * 1000 <= millis && millis <= time.max_seconds() * 1000 + 999
    ensures one_line(result)
```

The line of an event at a time in milliseconds since 1970, without the
line break that ends it.

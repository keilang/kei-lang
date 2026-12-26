# Package `std/cli`

std/cli: reads the arguments of a program into a struct (roadmap S13,
ADR 0135). The struct says everything once: the names, the types, what may
be left out and, in the comments, what `--help` shows.

    // Shows the largest rows of a CSV file.
    struct Args: Json {
        // The file to read
        file: Str,
        // Rows to show (10 if left out)
        rows: Option<Count>,
        // Print every column
        all_columns: Bool,
    }

    let args: Result<Args, cli.Stop> = cli.parse("top", os.args(io))
    match args {
        Ok(a) => { .. }
        Err(s) => { cli.stop(io, s) }
    }

- A field is an argument given by position: `top sales.csv`.
- An `Option` or a `Bool` is an option: `--rows 5` or `--rows=5`, and
  `--all-columns`. It is `None` or `false` when it is not given.
- An array takes the positions that are left if it is the last field given
  by position, else it is an option that may be given again and again. It
  is empty when nothing is given.
- An enum whose variants hold values is a command, `todo add --due 3 milk`:
  each variant is one, with the arguments that the struct it holds says.
  `Add "add"(Add)` names the command of the variant `Add`.
  It may be the whole type or the last field given by position.
- Another kind of value is given as JSON.

After `--`, everything is given by position. `-5` is a number, not an
option. The values are checked like JSON (`json.from_json`), so what
`parse` returns satisfies the `where` of its types.

## Contents

- [`Stop`](#stop)
- [`stop`](#stop-1)
- [`parse`](#parse)
- [`help`](#help)

## Types

### `Stop`

```kei
pub enum Stop {
    Help(Str),
    Wrong(Str),
}
```

Why a program does not go on: it was asked for help, or its arguments are
wrong. The text is what to show.

## Functions

### `stop`

```kei
pub fn stop(io: Io, s: Stop) -> Never
```

Shows s and ends the program: help on standard output with status 0, a
mistake on standard error with status 2.

### `parse`

```kei
pub fn parse<T: Json>(name: Str, args: [Str]) -> Result<T, Stop>
```

Reads the arguments args of the program called name.

### `help`

```kei
pub fn help<T: Json>(name: Str) -> Result<T, Stop>
    ensures match result { Ok(x) => false, Err(e) => match e { Help(text) => true, Wrong(text) => false } }
```

What `parse` returns for `--help`, for a program that shows it for more, as
when it is started without arguments.

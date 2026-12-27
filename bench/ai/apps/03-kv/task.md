Write `kv`, a key-value store in one file that survives being killed at any moment.

    kv FILE

It reads commands from standard input and writes a reply to standard output for each. A command is a line that ends with `\n`; its words are separated by one space. When no further input is waiting, all replies so far have been written out. At the end of the input the program ends with exit status 0.

| Command | Reply |
|---|---|
| `put KEY LEN`, then LEN bytes and `\n` | `ok` |
| `get KEY` | `value LEN`, then the LEN bytes and `\n`; or `none` |
| `del KEY` | `ok`, or `none` if there was no such key |
| `count` | the number of keys |
| `keys` | `keys N`, then the N keys, one per line, sorted by their bytes |
| `compact` | `ok` |
| anything else | `error` |

A KEY has 1 to 255 bytes, each from `!` (33) to `~` (126). LEN is decimal, at most 16777216. The bytes of a value can be anything. For a `put` with a bad KEY or LEN the reply is `error`, and the next line is read as a command.

FILE has this format, so that other programs can read it. It starts with the 8 bytes `KVLOG001`. Records follow. All numbers are unsigned and little-endian:

| Bytes | Field |
|---|---|
| 4 | CRC-32 (the one of zlib and PNG) of the rest of the record |
| 1 | 1 for a put, 2 for a delete |
| 2 | length of the key |
| 4 | length of the value (0 for a delete) |
| | the key, then the value |

A later record of a key replaces the earlier ones. `put` and `del` append a record (a `del` that answers `none` does not), and the reply comes only after the operating system has the record: whenever the process is killed with SIGKILL, everything that was answered is in FILE afterwards. (Surviving a power cut is not asked for.) `compact` replaces FILE by one that has only one put for each key, sorted by key. Killed at any moment, FILE is either the old or the new one, whole. The program may create other files whose names start with FILE and a dot; leftovers of them must do no harm.

At the start:

- A FILE that does not exist, or is empty, is a new store. The file is created at once.
- A last record that is incomplete (the file ends before it does), or that is complete but has a wrong CRC, is what a killed program left. It is removed from the file, and the store goes on without it.
- Anything else that does not fit the format (another beginning, or a wrong CRC, kind or length in a record that is not the last) is damage: the program writes `damaged` to standard error, leaves the file as it is and ends with exit status 2.

A store can be larger than the memory: with small keys, the program needs less than 100 MB of memory, even when the values together have several hundred megabytes. A single value fits in memory. 20000 small puts take less than 10 seconds, and so does opening a store of 200000 small records.

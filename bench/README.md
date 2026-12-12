# Benchmarks

Small programs that exercise the generated code: array loops (`sieve`),
arrays of structs updated in place (`records`) and string building
(`strings`). Every one is fully verified, so its runtime checks are erased.
`sieve.c` is the same sieve written by hand in C, as a reference.

```bash
cargo build --release && bench/run.sh
```

On a 4-core x86-64 Linux container (December 2026):

| bench | seconds |
|---|---|
| sieve | 0.83 |
| sieve.c (hand-written C) | 0.80 |
| records | 0.04 |
| strings | 0.19 (0.39 before literal pinning and the faster `to_str`) |

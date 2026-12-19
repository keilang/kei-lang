# Programs that found compiler bugs

The compiler fuzzer (`tests/fuzz`, roadmap R3,
[ADR 0073](../../docs/adr/0073-compiler-fuzzing.md)) generates proved
programs and checks what `kei` does with them. When it finds a bug, the
program that triggered it goes here so that the bug stays fixed:

1. `fuzz run` names the batch (`programs A..B`) and keeps its directory.
   Find the program that misbehaves and write it out as a standalone file:
   `target/fuzz show SEED > tests/fuzz_regressions/NAME.kei`.
2. Make it small: remove the functions, statements and `println` lines not
   needed to reproduce the bug, and keep the `requires` and `ensures` correct.
3. Write its expected output to `NAME.out` (the `// prints:` lines at the end
   of the `show` output are a start).
4. Fix the compiler. The case "the programs that found compiler bugs still
   run as they should" in `tests/cases/fuzz.json` builds every program here
   both verified and with `--no-verify` and compares the output with
   `NAME.out`.

A bug that is not about the output (the verifier rejects a correct program,
proves a false `ensures`, or `kei test` reports a broken contract) gets a
case of its own in `tests/cases/fuzz.json` instead.

No programs are here yet: the first 11,000 generated programs found no
compiler bugs.

# AI benchmark (vericoding)

Fifty tasks in which a model gets only the contract of a function and has
to write the body and its proof. The tasks cover arrays, strings, structs
and enums, recursion over numbers and recursive data, the standard library
with function values, structured concurrency and fixed-width integers.

Each file in `tasks/` is a reference solution that `kei verify --strict`
proves and `kei test --strict` passes. `score.py` turns it into a prompt
and scores answers:

```bash
sh tools/bootstrap.sh                           # target/kei
bench/ai/score.py list                          # the task names
bench/ai/score.py prompt 19-parse-nat           # the prompt for one task
bench/ai/score.py prompt 19 --with-spec         # with `kei spec` in front
bench/ai/score.py score 19 answer.kei           # PASS or FAIL with reasons
bench/ai/score.py selftest                      # every reference passes
```

The prompt keeps the comments, imports, types, `spec fn`s, contract-free
public functions (they are definitions the contracts use) and the signature
and contract of every other `pub fn`. It drops their bodies, private helpers
and `lemma fn`s, which belong to the reference proof.

An answer passes only if all of these hold:

- `kei cert --strict` on it reports `ok`.
- Every public function the task asks for exists, with the same signature,
  `requires` and `ensures`, and reaches the reference's level (normally
  `proved+tested`). Adding a `decreases` clause is allowed, since a recursive
  body needs one.
- Every given `spec fn`, type and contract-free public function is unchanged.
- Nothing is assumed or trusted: no escapes and no `extern`.

So an answer cannot pass by weakening a contract, changing a definition
that a contract uses, or skipping the proof. `tests/cases/bench_ai.json` checks that
every reference passes and that answers which change the task fail.

Results are in [`results/`](results/). The design is in
[ADR 0041](../../docs/adr/0041-vericoding-benchmark.md) (Japanese).

# AI benchmark (vericoding)

Tasks in which a model gets only the contract of a function and has to write
the body and its proof. The fifty in `tasks/` cover arrays, strings, structs
and enums, recursion over numbers and recursive data, the standard library
with function values, structured concurrency and fixed-width integers. The
thirty-two in `hard/` need longer proofs, such as stable matching, shortest
paths, inserting into a balanced tree and the tower of Hanoi.

Each file is a reference solution that `kei verify --strict` proves and
`kei test --strict` passes. `score.py` turns it into a prompt and scores
answers:

```bash
sh tools/bootstrap.sh                           # target/kei
bench/ai/score.py list                          # the task names
bench/ai/score.py prompt 19-parse-nat           # the prompt for one task
bench/ai/score.py prompt 19 --with-spec         # with `kei spec` in front
bench/ai/score.py score 19 answer.kei           # PASS or FAIL with reasons
bench/ai/score.py selftest                      # every reference in tasks/ passes
bench/ai/score.py selftest bench/ai/hard/*.kei  # and in hard/ (a minute)
```

The prompt keeps the comments, imports, types, `spec fn`s, contract-free
public functions (they are definitions the contracts use) and the signature
and contract of every other `pub fn`. It drops their bodies, private helpers
and `lemma fn`s, which belong to the reference proof, and everything after
the line `// The rest belongs to the reference proof: a prompt leaves it out.`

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
every reference in `tasks/` passes and that answers which change the task
fail. CI does not prove `hard/`, which would add most of a minute to it, so
run that selftest after a change to the prover.

## Running models

`run.py` gives tasks to models through the Claude Code CLI, which must be
signed in. A model gets the prompt, `kei spec` and one tool, `check`, which
proves and tests a complete file a limited number of times. It has no shell
and no files, so it cannot look at a reference.

```bash
bench/ai/run.py run OUT --models claude-opus-5-5,claude-opus-5-6
bench/ai/run.py run OUT --models claude-opus-5-5,claude-opus-5-6 \
    --dir hard --checks 10 --reps 3 --effort max
bench/ai/run.py report OUT                      # tables, as Markdown
bench/ai/run.py errors OUT                      # what the failed checks said
```

Compare models only within one `run`: they then take turns on the same tasks
under the same load. Repeat before you trust a small gap (`--reps`; `report`
says how often two equally good models would differ as much). Some answers in
`hard/` keep Z3 busy for minutes, so use few `--jobs` there. An interrupted
`run` goes on where it stopped when you give the same command again.

Results are in [`results/`](results/). The design is in
[ADR 0041](../../docs/adr/0041-vericoding-benchmark.md) (Japanese).

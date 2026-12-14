# Results

## Pilot: Claude Sonnet 5.5, 10 tasks, agent loop

Setting: the model ran as an agent with a shell, read `kei spec`, and could
run `kei verify --strict` and `kei test --strict` on its answer at most 6
times per task. It did not see the reference solutions. Every answer was
then scored independently with `score.py`.

| Task | Result | `kei verify` runs |
|---|---|---|
| 05-binary-search | pass | 1 |
| 09-rotate | pass | 1 |
| 12-dot | pass | 1 |
| 15-remove-value | pass | 1 |
| 19-parse-nat | pass | 1 |
| 28-stack | pass | 1 |
| 33-gcd | pass | 2 |
| 35-tree-depth | pass | 2 |
| 44-parallel-sum | pass | 1 |
| 50-balanced | pass | 1 |

10 of 10 passed; 8 passed on the first `kei verify` run. The two answers
that needed a second run were fixed from the diagnostics alone: a missing `decreases` on a
recursive function (K0215), and a recursive call whose `requires` needed a
lemma that tree sizes are non-negative (K0302).

The 33-gcd answer added `decreases b` to the public function. The first
version of the scorer compared contract hashes, which include `decreases`,
and rejected it; the scorer now ignores an added `decreases`.

The ten tasks were picked to cover each category once or twice and include
the ones whose reference needs a lemma (19, 35, 50). The full fifty have not
yet been run with a model.

Two tasks were changed after this pilot, before any model was scored on
them, because their reference proofs were unstable under load:
32-fib now asks for the Fibonacci number modulo 1000000007, and
48-xor-cipher became 48-xor-pad (a one-time pad, with no `%` inside a
quantifier).

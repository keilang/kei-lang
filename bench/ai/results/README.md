# Results

## Claude Opus 5.5 and Claude Opus 5.6, every task

22 December 2026, with `run.py`: Claude Code 2.1.312 on one Mac mini (M5
Pro, 15 cores), kei built from `95a98ee`. Both models got the same prompt,
the same reference (`kei spec`) and the tool `check`, at most 6 times for a
task in `tasks/` and 10 times in `hard/`. They took turns on the same tasks,
so both met the same load. [`2026-12-22-opus.tsv`](2026-12-22-opus.tsv) has
one line per run.

| Tasks | Effort | Passed | On the first check | Output tokens | Model time | Cost |
|---|---|---|---|---|---|---|
| `tasks/`, all 50 | medium | 50/50 · 50/50 | 49/50 · 49/50 | 0.92 (0.88–0.96) | 0.87 (0.84–0.90) | 0.96 (0.94–0.98) |
| `hard/`, 28 tasks | medium | 45/45 · 45/45 | 24/45 · 28/45 | 0.62 (0.51–0.76) | 0.58 (0.48–0.70) | 0.65 (0.54–0.79) |
| the same 28 | max | 28/28 · 28/28 | 21/28 · 19/28 | 0.63 (0.51–0.79) | 0.58 (0.47–0.73) | 0.65 (0.52–0.80) |
| `hard/`, 4 on lists and trees | medium | 3/12 · 9/12 | 0/12 · 0/12 | 0.98 (0.63–1.51) | 0.95 (0.60–1.50) | 0.97 (0.67–1.41) |
| the same 4 | max | 2/4 · 4/4 | 0/4 · 0/4 | 0.38 (0.19–0.75) | 0.36 (0.18–0.71) | 0.41 (0.19–0.81) |

"Passed" and "on the first check" give 5.5 · 5.6. The other columns are 5.6
divided by 5.5: the geometric mean over the tasks, with its 95% bootstrap
interval. Model time leaves out the time that `check` took.

- **Most tasks do not tell the two apart.** Both passed all of `tasks/` and
  28 tasks of `hard/` in every run, and neither passes more of them on the
  first check (two equally good models would differ this much in 44% of such
  measurements at medium, and in 73% at max).
- **Opus 5.6 needs less for the same result.** On those 28 tasks it took
  about 0.6 times the output tokens and the time, at both effort levels.
- **It may be stronger on the hardest ones.** The other four tasks are proofs
  about lists and trees. At medium, Opus 5.5 passed 3 of 12 runs and Opus 5.6
  passed 9 of 12; two equally good models would differ this much in 1% of
  such measurements. But these four were repeated because the first round had
  shown a gap, and that favours one. The runs after that round, at both effort
  levels, give 4 of 12 against 9 of 12 (4%).
- **Effort max takes six times the tokens and the time of medium**, for both
  models. On the 28 tasks it cannot pass more, since medium passes them all,
  but the first check passes more often: in 71% of the runs, against 58% at
  medium.

What this does not show:

- One task is one function with its proof. Long work in a large codebase may
  separate the models more, or less.
- Opus 5.6 wrote the contracts of `hard/`, and thirteen of the tasks (70 to 82)
  after a trial had shown that both models pass the easier ones.
- The same effort name does not mean the same setting in two models. The
  table compares what you get for the same `--effort`.
- The proofs of the four tasks ran up against the time limits of kei on a busy
  machine: the three failures of Opus 5.5 on 80-hanoi at medium are answers
  whose proof did not end within 10 minutes. The limits were the same for
  both, but with other limits both might pass more often.

How many calls of `check` each run needed, in the order of the repetitions
(the run of Opus 5.5 on 69-stack-machine at max was stopped after 90 minutes,
so it has no totals and the ratios leave it out):

| Task | medium, 5.5 | medium, 5.6 | max, 5.5 | max, 5.6 |
|---|---|---|---|---|
| 51-max-subarray | 1 | 1 | 1 | 1 |
| 52-transpose | 2 | 4 | 2 | 1 |
| 53-add-digits | 1 | 1 | 1 | 1 |
| 54-polynomial | 1 | 1 | 1 | 1 |
| 55-queue | fail, fail, fail | 10, fail, 9 | fail | 7 |
| 56-bezout | 1 | 1 | 1 | 1 |
| 57-factorize | 2 | 1 | 1 | 1 |
| 58-duplicate | 1 | 1 | 1 | 1 |
| 59-first-missing | 6 | 3 | 1 | 1 |
| 60-invert | 1 | 1 | 1 | 1 |
| 61-kth-smallest | 1 | 1 | 1 | 1 |
| 62-union | 1 | 1 | 1 | 1 |
| 63-tree-delete | 3 | 1 | 1 | 1 |
| 64-run-length | 5 | 3 | 3 | 4 |
| 65-merge-spans | 5 | 1 | 2 | 4 |
| 66-three-colors | 2 | 1 | 1 | 2 |
| 67-heap-push | 1 | 3 | 1 | 3 |
| 68-balanced-insert | 9, 8, 3 | 7, 6, 6 | 5 | 2 |
| 69-stack-machine | fail, fail, fail | 8, fail, fail | fail | 8 |
| 70-order-or-cycle | 1, 1, 1 | 2, 1, 1 | 1 | 1 |
| 71-stable-pairs | 3, 1, 1 | 3, 2, 3 | 1 | 1 |
| 72-prime-divides | 1, 3, 4 | 1, 1, 1 | 1 | 1 |
| 73-two-remainders | 3, 1, 2 | 1, 1, 1 | 2 | 1 |
| 74-multiply-digits | 7, 4, 3 | 2, 4, 3 | 2 | 2 |
| 75-find-loop | 1, 1 | 1, 1 | 1 | 1 |
| 76-two-colors | 2, 3 | 2, 4 | 2 | 2 |
| 77-shortest-paths | 1, 1 | 2, 2 | 1 | 2 |
| 78-longest-rise | 1, 2 | 1, 1 | 1 | 2 |
| 79-disjoint-spans | 1, 1 | 1, 1 | 1 | 1 |
| 80-hanoi | fail, fail, fail | 9, 5, 6 | 4 | 3 |
| 81-fibonacci-sum | 2, 3 | 2, 1 | 2 | 1 |
| 82-unique-factors | 2, 1 | 2, 1 | 1 | 2 |

All failures are on tasks whose contract compares lists or trees with `==`.
To the prover that is a recursive function, so even `a == b ==> b == a` needs
a lemma by induction, and a proof that lacks it runs for minutes before the
prover gives up.

The verifier has since become stricter: what was proved of a function is used
only where it was proved
([ADR 0105](../../../docs/adr/0105-proved-facts-where-they-were-proved.md)).
Of the 264 answers that passed, 259 also pass with it. The other five, three
of 64-run-length and two of 55-queue, still pass their tests, but the prover
no longer finds their proofs. The tables keep the scores of the day, because
the models never saw what the new verifier would have told them. (For
80-hanoi only the proofs were run again: testing those answers takes more
than 15 GB of memory, because values made by a contract are not freed.)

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
the ones whose reference needs a lemma (19, 35, 50).

Two tasks were changed after this pilot, before any model was scored on
them, because their reference proofs were unstable under load:
32-fib now asks for the Fibonacci number modulo 1000000007, and
48-xor-cipher became 48-xor-pad (a one-time pad, with no `%` inside a
quantifier).

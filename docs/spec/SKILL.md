---
name: kei
description: Write, fix and verify code in the Kei language (.kei files, kei.mod). Use whenever a task reads or changes Kei source, contracts or proofs.
---

# Writing Kei

Kei proves programs correct: each function has a contract (`requires`, `ensures`) and the compiler proves the body with an SMT solver, generates property-based tests from the contract, and builds only proved code.

Before writing or changing Kei, run `kei spec` once and read all of its output. It is the complete language reference followed by worked proof patterns, and it matches the installed compiler. Do not rely on other languages' habits: Kei has no semicolons, no shadowing, no null, no exceptions and no implicit conversions.

## The loop

1. Save a baseline: `kei cert PATH > /tmp/old.json` when changing existing code.
2. Write the signature and the contract first, then the body.
3. `kei check PATH --json` until there are no diagnostics. `kei fix PATH` applies the suggested fixes.
4. `kei verify PATH --strict --json`. For each `K0301` and `K0302`, read `replay.status`: `reproduced` means the code is wrong (fix the code); `not_reproduced` means the proof lacks a fact (strengthen a loop invariant, add an `assert`, or split the function); `fails_elsewhere` means the run failed at another line first (fix that one, then verify again).
5. `kei verify PATH --spec-check --json` and strengthen weak contracts (`K0305`, `K0306`); fix contradictory ones (`K0304`).
6. `kei test PATH --strict`, then `kei build PATH --strict`.
7. `kei fmt PATH`.
8. `kei cert PATH > /tmp/new.json` and `kei cert --diff /tmp/old.json /tmp/new.json`; put `kei review --markdown` in the pull request and explain every item under "Read these".

`kei explain CODE` explains any diagnostic. With the MCP server (`kei mcp`), use its `kei_*` tools instead of the shell commands.

## Rules

- Never weaken a contract to make a proof pass. If the contract looks wrong, say so and stop.
- Never use `--no-verify`, `--allow-tested`, a raised `--timeout` or `extern fn`. Always pass `--strict`.
- Take the narrowest capability (`Console`, `Fs`, `Net`, `Clock`, `Rand`, `Env`, `Proc`) and keep logic in pure functions.
- When a proof is stuck, simplify the code before adding annotations.

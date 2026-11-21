# Architecture decisions, stream H: test infrastructure and flakes — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests (for a flake, a reproduction of its cause), run them and see them fail for the stated reason, then implement.**

**Scope.** Stale goldens, stale binaries and load flakes in the test suites, one Gitea issue per task, each on its own branch from the integration branch, landed before the next starts. A flake counts as fixed only once it has a cause: reproduce it under load (a parallel `stress` or a second test run) before the fix, loop the file under load after it. Without a reproduction in about 60 loaded runs, the issue gets a comment naming what the next sighting should capture and stays open.

| Task | Issue | Area | Branch | Kind |
|---|---|---|---|---|
| 1 | #409 | fin-wasm fonts golden | `arch-409-fonts-golden` | golden |
| 2 | #400 | test binaries in `$CARGO_TARGET_DIR` | `arch-400-*` | code |
| 3 | #406 | agent-codex-probe launch cwd | `arch-406-*` | flake |
| 4 | #401 | projects.test moved project | `arch-401-*` | flake |
| 5 | #407 | control.test store budget | `arch-407-*` | flake |
| 6 | #411 | console-plugin non-TTY timeout | `arch-411-*` | flake |
| 7 | #389 | agent-attribution argsHash | `arch-389-*` | flake (maybe #400) |
| 8 | #381 | fin-workers EAGAIN spawn | `arch-381-*` | flake |

Not in this stream: #405, #394 and the second half of #380 (they wait for the owner's `u2-s1` branch).

**Global constraints.** `AGENTS.md`; parked branches are not touched (only the smallest additive edit in a file on their list, named in the handoff). Timing bounds follow the repo's convention: asserted only under `FIN_STRICT_TIMING=1` (#410).

---

## Task 1: the fin-wasm fonts golden after FIN_TEXT_REVISION 4 (#409)

**Problem.** `crates/fin-wasm/tests/fonts.rs` `measure_with_fetched_fonts_equals_native` fails on the integration branch: `tests/golden/fonts.json is stale`. The issue guessed the fetched font bytes changed. They did not: the regenerated golden differs only in `frames` (all eight plan hashes); `fonts` and `project` are byte-identical.

**Cause (verified).** `25259290a` (#225, "stop laying out caption lines after maxLines + 1") bumped `fin_text::FIN_TEXT_REVISION` from 3 to 4. A measured plan names its engine (`Plan.text_engine`, `fin_text::Measurer::fingerprint()`, which contains `rev/<FIN_TEXT_REVISION>`), so every measured frame's hash moves with the revision. #225 and the golden's last bless (`71c99b113`, schema 8) were on separate branches; neither saw the other. With the constant set back to 3 locally, the committed golden passes unchanged: the caption layouts of `17-captions` are the same (no caption there exceeds its `maxLines`), so the change is the engine name alone, not a regression.

**Files.** `crates/fin-wasm/tests/golden/fonts.json` (re-blessed); `crates/fin-wasm/tests/fonts.rs` (stale message, if decided); `crates/fin-wasm/tests/node/t0.mjs` reads the golden (no change).

**Open design points** (recommendation first):

1. **Re-bless or treat as regression.** (a) *Recommended:* re-bless; the only change is the intended revision in the engine fingerprint. (b) Hold: nothing in the evidence points to a layout change.
2. **Say why a golden is stale.** (a) *Recommended:* the stale assertion names which top-level keys differ (`frames` only, `fonts`, `project`) and, when only `frames` do, the current engine fingerprint, so the next revision bump reads as one at a glance. (b) Leave the message as it is.

- Decided (design review, 2026-11-21): 1 (a): the rev-3 experiment reproduces all eight committed hashes with today's layout code, so the fingerprint string is the only change. 2 (a) with an addition: the golden records the engine it was blessed under (top-level `textEngine`, a measured frame's `text_engine`), and the stale message names the differing keys and says either "the engine changed (was A, now B): expected after a revision or shaping-dependency bump" or "the engine is unchanged, so the plans changed: find the cause". Printing only today's fingerprint would read the same for a bump and for a real plan change. `t0.mjs` ignores the extra key. After blessing, the golden diff must be the eight `frames[].blake3` plus `textEngine`, `fonts` and `project` byte-identical; the Node run uses a wasm build made at rev 4. No escalation: test and golden only.

- [x] **Step 1.** The failing test exists (the stale golden on the integration head).
- [x] **Step 2.** (if 2a) the message change; `FIN_WASM_FONTS_BLESS=1 cargo test -p fin-wasm --test fonts`; the test and the Node run (`tests/node/t0.mjs` under `pnpm test`) pass.
- [x] **Step 3.** Full set, review, land; the commit says why the bless is right. Full set: `cargo test --workspace` and `pnpm test` pass apart from #397 (asset-url FileHandle) and two setup misses in a fresh worktree (no production fin-node build: the `fin` server tests and `agent-claude-shell` pass once it is built); `node scripts/gates.mjs` 50/50. Codex review: no blockers, both message suggestions taken.

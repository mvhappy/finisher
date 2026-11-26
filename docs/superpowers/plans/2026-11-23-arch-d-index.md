# Architecture D-items, follow-up plans: index and build order

*Written 2026-11-23 (CET) for the open rows of the owner's architecture decisions of 2026-11-19
(arch spec §2, D38–D55) and readiness-audit row XCUT-8. Each plan below was drafted against the
code, reviewed by Codex for gaps and spec contradictions, and carries its review fixes. Owner
questions are listed at the end of each plan; the owner answered all 21 on 2026-11-23, recorded
there as "Decided (owner, 2026-11-23)" and on each issue. Every answer is the recommended option
except three: command aliases live until the next major release only and there is no rename gate until
the first public release (D54 plan, Task 1), and presence also shows people's playhead and
selection (D50 plan, Tasks 7 and 9).*

## The plans

| Plan | Arch row | Issues | Tasks |
|---|---|---|---|
| `2026-11-23-arch-registries.md` | XCUT-8 | #230 | 10 (Task 4 one PR per feature) |
| `2026-11-23-arch-seen-rev.md` | D41 | #303, #350 | 10 (Task 9 moved to the D50 plan) |
| `2026-11-23-arch-subject.md` | D53, D44 | #309 (#242) | 8 (5a, 5b) |
| `2026-11-23-arch-errors.md` | D51 | #323, #322 | 7 (with 3b: owner yes) |
| `2026-11-23-arch-fin-commands.md` | D54 | #325 | 6 (7G Batch F) |
| `2026-11-23-arch-job-inputs.md` | D38 | #327 | 7 |
| `2026-11-23-arch-store-seam.md` | D55 | #326 (#215, #216) | 8 |
| `2026-11-23-arch-client-gates.md` | D49 | #317 (#148) | 7 |
| `2026-11-23-arch-client-additions.md` | D50 | #319 residual, #321 | 9 |
| `2026-11-23-arch-vocabularies.md` | D47, D48 | #314, #315 (cheap-now part), #316 | 7 |

Built or in progress elsewhere, not planned here: D39/D40 (`2026-11-19-arch-schema9.md`), D45,
D46 (#312, #439), D47 artifact kinds (#313, #451), D52 (#324), D42/D43 (`2026-11-19-arch-same-branch.md`).

## Cross-plan rules (coordinator, 2026-11-23)

1. **Generated registries.** `2026-11-23-arch-registries.md` owns `scripts/regen.mjs`,
   `scripts/gen-registries.mjs`, the registry drift gate and `.gitattributes`, and defines the one
   regeneration order (its Task 1). The errors and fin-commands plans each add one emitter file and
   follow that order.
2. **Error catalogue source.** Rust rows in `crates/fin-errors` (errors plan Task 1), exported as
   JSON Schema into contracts; D51's "catalogue in contracts" is that generated output.
3. **`ClientContext` `branch?`/`rev?`** is the D50 plan's Task 2 only, after the seen-rev plan's
   Tasks 4 and 7.
4. **Schema 9 riders** (owner, 2026-11-23: all four join). Persisted-format changes in the
   breaking 8 → 9 step, stacked on `arch-d40-schema9` before its Task 8: seen-rev Task 1 (`Tx.seenRev`),
   subject Task 6 (`Tx.subject`, `Tx.stack`), vocabularies Tasks 3 (generator member) and 5
   (transition kind and params). Seen-rev Task 1 and subject Task 6 edit the same `Tx` literals:
   build them on one rider branch. Masks (vocabularies Task 6) and caption pins (Task 4) are later
   additive steps; step numbers are taken when each lands.
5. **Migration numbers** (owner, 2026-11-23). Schema 9 keeps store migration `m0012`; U2 stage 2
   renumbers to `m0013` and stage 3 to `m0014`. (Later, 2026-11-26: #639's present mark took `m0014`; stage 3 is `m0015`/15, sub-project 4 §4.9.5.)

## Build order

Five lanes. A lane is one build stream working its tasks in order; lanes run in parallel. Tasks
that wait on a running stream say so in their plan's Dependencies section.

| Lane | Kind of work | Order |
|---|---|---|
| A. Contracts and registries | TypeScript, scripts; light builds | registries 1, 2 → subject 1 (predicates; it rewrites the rule field the drains move) → registries 3, 4a–4f, 5 → subject 2, 3, 5a → registries 9, 10. Later: registries 6 and subject 4, 5b after `sp7g-f21-plan-reach`; registries 7, 8 after `svg-fonts` and the open `sp6b2-*` branches |
| B. `fin` contract | Rust (`fin`, new `fin-errors`), contracts | errors 1 (hand-written index until registries 2 lands) → fin-commands 1 → 3 → 5 → errors 2, 3 → fin-commands 2, 4a–4d → errors 6. Errors 5 after client-additions 1 (both edit the agent runtime). fin-commands 6 after registries 2 and 7G Tasks 11–14 |
| C. Model and schema 9 riders | Rust (`fin-core`, `fin-store`); heavy builds | now: seen-rev 2, vocabularies 1, 2; the rider branch (seen-rev 1 + subject 6), vocabularies 3, 5, on `arch-d40-schema9`. After schema 9 merges: seen-rev 3, subject 7, 8, vocabularies 4, 6; vocabularies 7 after 6F (#148) |
| D. Client | `fin-wasm`, preview package, Playwright | client-additions 1, 3, 4, 7 → client-gates 1, 2, 5. After schema 9: client-gates 4, 6. After 6F Task 16: client-gates 3, client-additions 5, 6, 9. After seen-rev 4 and 7: client-additions 2, 8; client-gates 7 last |
| E. Cell seams | Rust (`fin-store`, `fin-media`, `fin-workers`, `fin-node`), finisherd jobs | now: store-seam 1, 2, job-inputs 1. Store-seam 3–5 with or before U2 stage 2 (#215), 6–7 between stage 2 and stage 3 (#216), then 8. Job-inputs 2–7 after schema 9 (its Tasks 5–9 and 13) |

Seen-rev 4, 5 wait for `sp7g-f21-plan-reach`; 7, 8 for `sp7g-b4-apply` and seen-rev 4; seen-rev
6 and 10 follow 3 and 4. Lane collisions to watch: `apps/finisherd/src/handlers.ts` (registries 6,
seen-rev 4, subject 4: registries 6 first); `agent/runtime*.ts` (client-additions 1 before errors
5); the generated core types (every lane: regenerate with `pnpm regen` after a merge once
registries 1 lands).

# arch-309-predicates-parked

Goal: plan `2026-11-23-arch-subject.md` Task 4 (#309, D53: the parked files' principal kind
checks go through `principal-is.ts`, gate `scripts/check-principal-kind.mjs`) and Task 5b
(#242: `diagnostics.export` honours `content: true` only for a person present).

Status: done, in review (Batch B). Stacked on `arch-309-predicates` (Task 3).

Next step: Codex review of Batch B; merge after Task 3; #242 closes after this merges.

Deferred (a site `arch-309-rollback-person` changes too; change it after that branch lands):
- `agent/rules.ts` `input.principal.kind !== "agent"` → `isAgentSession`; marked
  `// kind-check: deferred until arch-309-rollback-person lands (#309)`.
- `chain/resolve.ts` `restricted = … p.kind === "device"` → `isDevice`; a marker on the line
  conflicts with that branch, so it is in the gate's `DEFERRED` list: drop the entry with it.

Blockers/questions:
- 5b: the chain already refuses `content: true` (needs human-only `diagnostics.admin`) to a
  console not present, so the handler check is defence in depth: its test covers the chain
  and `askerOf(...).present` in-process for both origins, and the server for a known session.

Last verification: see the final commit's report (gate tests, the six suites, finisherd
typecheck, gates).

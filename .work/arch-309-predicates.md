# arch-309-predicates

Goal: plan `2026-11-23-arch-subject.md` Task 3 (#309, D53): principal kind checks outside the
parked files go through `packages/contracts/src/principal-is.ts`. No behaviour change.

Status: done, in review. Stacked on `arch-309-subject-bind` (Task 2).

Next step: review with batch A; then merge after Task 2.

Deferred (overlaps `arch-309-rollback-person`, a site on a line next to one it changes):
- `agent/rules.ts` `input.principal.kind !== "agent"` → `isAgentSession` (and its import).
- `chain/resolve.ts` `restricted = … p.kind === "device"` (txPaths) → `isDevice`.

For Task 4 (parked files):
- `plugins/host/rights.ts` `sessionless = input.invoker.kind === "agent"` is a site the plan's
  Task 4 list does not name (`isAgentSession`).
- Not-sites the gate will match and must mark: `auth/handshake.ts` `switch (ref.kind)`
  (credential refs); `packages/contracts/src/auth.ts` `SUBJECT_KINDS.has` (the schema rule of
  who carries a subject); `agent/job-policy.ts` `HOSTED_KINDS.has(job.kind)` (job kinds).
- `plugins/host/keys.ts` `principalClass` is marked `// kind-classifier:` above an `if`, not
  a `switch`: the gate should accept the marker there, or the function be a `switch`.

Blockers/questions: none.

Last verification: see the final commit's report (3.1 suites, contracts + chain.test,
finisherd typecheck, gates).

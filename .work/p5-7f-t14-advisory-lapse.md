# p5-7f-t14-advisory-lapse

Goal: #980 review fixes 1-4 (advisory lapse on registry revocation, install identity after verify, parse the hashed manifest bytes, spec 6.5 crash loops as built), integrated with #899 (`disabledBy`, `held()`).

Status: merged origin/sp4c-edit-breadth; `lapsable()` is now `held()` (enabled, or `disabledBy: advisory`); a person's disable of a revoked plugin lapses nothing (tests in `plugins-hooks-revoked.test.ts`).

Next step: none if verification is green; then land.

Blockers/questions: none.

Last verification: see the merge's verification commit (vitest on hooks/plugins suites, `pnpm --filter finisherd typecheck`, `node scripts/gates.mjs`, `scripts/land-check.sh`).

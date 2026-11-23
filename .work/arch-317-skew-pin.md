# arch-317-skew-pin

## Goal
Plan 2026-11-23-arch-client-gates Task 5 (#317, D49): pinned N-1 client build and its pin gate.

## Status
- Implemented: third_party/skew-client.json (commit null at firstClientSchema 8), scripts/build-skew-client.mjs, scripts/check-skew-pin.mjs (registered in gates.mjs), tests, arch spec §24 note.

## Next step
- Review, then merge into sp4c-edit-breadth.
- When the tree reaches schema 9: set the pin's commit to the last integration commit at schema 8 (S1 then required).

## Blockers/questions
- None. Pre-existing on integration: check-clippy-config fails on fin-node analysis_cache_io.rs / analysis_support/mod.rs (from #510), not this branch.

## Last verification (2026-11-23)
- node --test scripts/check-skew-pin.test.mjs scripts/build-skew-client.test.mjs: 24/24 pass.
- pnpm test:gates: 699 tests, 692 pass, 6 skipped, 1 fail (the pre-existing clippy-allow finding).
- gates.mjs node steps: 37/38 pass (same finding); the 12 cargo steps not run (JS-only change, disk near floor).

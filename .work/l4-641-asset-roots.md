# l4-641-asset-roots (#641)

## Goal
Close #641's residuals: Roots.project from the store (built), a console verb and audit row for
media.folder.map (built), offline `fin asset add` of project-folder files (plan arch-schema9
Task 9 point 3).

## Status
- Parts 1 and 2 built and reviewed; part 3 not built.

## Next step
- Owner answer on part 3; until then, nothing to build here.

## Blockers/questions
- Part 3 (owner): `fin` has no offline mode apart from `project rebuild` (the snapshot backend is
  a test-only hook) and does not link fin-probe. Recommended: drop point 3 and record that in
  the plan/spec.

## Last verification
- vitest (root config, test-hooks addon): fonts, media-matte, media-roots, media-folder-map,
  agent-adopt-roots, console, media-vetted, device-roots, contracts audit: 167 passed.
- cargo test -p fin-node --test render_facts --test media_roots: 42 passed; clippy -D warnings
  (with and without --all-targets) clean; finisherd typecheck clean.

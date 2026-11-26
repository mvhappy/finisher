# l4-641-asset-roots (#641)

## Goal
Close #641's three residuals: Roots.project from the store, a console verb and audit row for
media.folder.map, offline `fin asset add` of project-folder files (plan arch-schema9 Task 9.3).

## Status
- Part 1: fin-node resolves `project`/`legacy` under `store.project_dir()` (`Roots::in_store`)
  in facts::read (render, render facts), matte source_of (matteSource, prepareMatteJob) and
  fonts set_roots. The materialiser (`materialiseMediaInputs`, used by media/asset/listen jobs)
  holds no store by design (#327): its roots stay the caller's.
- Part 2: `finisherd folder map <id> <dir>`; audit kind `media.folder.map {folderId, moved?}`.
- Part 3: not built; owner decision (see Blockers).

## Next step
- Owner answer on part 3 and on the store-free materialiser; then build or drop.

## Blockers/questions
- Part 3: offline `fin` is a test-only hook and `fin` does not link fin-probe; rooting files
  offline needs either fin-probe in the shipped CLI or a test-only probe.
- Materialiser: anchor it to a store (Engine method) or keep it store-free as #327 designed.

## Last verification
- cargo test -p fin-node --test render_facts --test media_roots: pass; clippy -D warnings
  (with and without --all-targets): clean.
- vitest contracts audit.test.ts; finisherd media-roots, media-folder-map, media-vetted,
  device-roots, console: pass (console's two spawn tests time out at 5 s under load, pass at 60 s).
- finisherd typecheck: pass.

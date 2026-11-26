# l4-778-export-check

## Goal
#778: `checkExportOutput` must not expand a render worker's sample tables in finisherd past the
in-process limit (1 Mi a track), with no regression for exports up to 10 M samples a track.

## Status
Done, committed: in-process check at 1 Mi; over it, `MEDIA_LIMIT {inProcessLimit}` hands the
export to the cold `media.exportCheck` kind (worker checks at 10 M); over 10 M refused in
process as before; worker check bounded by 45 s from the commit hook's start (WAIT_TIMEOUT,
job cancelled).

## Next step
Coordinator review and merge into sp4c-edit-breadth.

## Blockers/questions
None.

## Last verification
- cargo test -p fin-node --features test-hooks --test export_check --test render_facts: pass
- cargo test -p fin-workers --features test-hooks --test media_probe --test media_look: pass
- cargo test -p fin-probe, -p fin-container, -p fin-jobs; fin-media no_host_paths, render_types: pass
- cargo clippy (fin-node, fin-container, fin-probe, fin-media, fin-workers; all targets, with
  and without test-hooks): clean; cargo fmt --check: clean
- finisherd typecheck: clean
- vitest media-export-check, media-probe-worker, media-render-kind, fin-node exports(-pin): pass

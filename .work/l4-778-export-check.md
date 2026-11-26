# l4-778-export-check

## Goal
#778: `checkExportOutput` must not expand a render worker's sample tables in finisherd past the
in-process limit (1 Mi a track), with no regression for exports up to 10 M samples a track.

## Status
Done, committed: in-process check at 1 Mi; over it the cold `media.exportCheck` kind checks
at 10 M (probe slot only, interactive priority, budget = hook bound less copy share and 15 s);
over 10 M refused in process as before. Review of ce6c8ac26 applied (blocker + optionals).

## Next step
Coordinator merge into sp4c-edit-breadth (sp4c-edit-breadth merged in, media.exportCheck a kinds/ descriptor).

## Blockers/questions
- A check that still times out fails the commit and the engine removes `out/`: no retryable
  hook outcome exists (reported to the coordinator, not built).

## Last verification
- cargo test -p fin-node --features test-hooks --test export_check --test render_facts: pass
- cargo test -p fin-workers --features test-hooks --test media_probe --test media_look: pass (one media_look SIGSEGV, not reproduced in 3 reruns; noted on #287)
- cargo test -p fin-probe, -p fin-container, -p fin-jobs; fin-media no_host_paths, render_types: pass
- cargo clippy (fin-node, fin-container, fin-probe, fin-media, fin-workers; all targets, with
  and without test-hooks): clean; cargo fmt --check: clean
- finisherd typecheck: clean
- vitest media-export-check, media-probe-worker, media-render-kind, fin-node exports(-pin): pass

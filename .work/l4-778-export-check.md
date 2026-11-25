# l4-778-export-check

## Goal
#778: `checkExportOutput`'s demux of a worker's export must not allocate with the worker's
sample tables in finisherd.

## Status
Fix and tests committed: the demux runs under `fin_probe::IN_PROCESS_MAX_SAMPLES`; over it is
`PLAN_MISMATCH {what: container, actual: MEDIA_LIMIT, limit, max}` before any table expands.

## Next step
Coordinator review and merge into sp4c-edit-breadth.

## Blockers/questions
- Exports over 1 Mi frames a track (about 4.85 h at 60 fps) now fail at commit after rendering;
  preflight does not refuse them up front. Owner decision: preflight bound or accept.

## Last verification
- cargo test -p fin-node --features test-hooks --test export_check --test render_facts: pass
- cargo test -p fin-container: pass
- cargo clippy -p fin-node -p fin-container --all-targets (with and without test-hooks): clean

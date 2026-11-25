# l4-218-libuv-bound

## Goal
#218 NODE-10: one shared limiter (budget, deadlines, stuck mounts) for every fs call on an
original path in finisherd; fin-probe's permit lets go of a holder stalled past its hold.

## Status
- Done: fin-probe gate hold (`PERMIT_HOLD`, `STALLED_PERMITS`); `media/original-fs.ts` + tests.
- Open: route svg-check (lstat, stagedBlake3, stageProbe), materialiser `canonicalPaths`
  (media.thumbs and every materialising kind), native probes (probe.ts, probe-worker, pcm,
  proxy, frames, template-check); sweep media/ and jobs/kinds/ for other original fs calls.
- Open: spec (media engine §6.1 MEDIAIO-2 note, readiness/NODE-10 rows).

## Next step
Route the named callers through `ORIGINAL_FS`.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-probe --test probe_stalled --test probe_busy --test probe_memory: pass.
- vitest media-original-fs.test.ts (no-globalSetup config): 6 pass; tsc finisherd: clean.

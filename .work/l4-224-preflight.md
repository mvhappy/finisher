# l4-224-preflight (#224 owner decision 2026-11-26: refuse before the job)

## Goal
Media jobs whose sources' sample tables need more memory than the job's rule allows on this
host fail before the worker gets them: MEDIA_LIMIT {limit: memory, needed, allowed, asset?}.

## Status
- Engine: KindSpec.memoryCheck at dispatch and after prepare (when extra); cause memory, never retried.
- Estimate: media/table-memory.ts (render phases as a max); pools: media/audio-readers.ts (sounding
  tracks, 1 s block release); prepared sources: media/prepared-tables.ts (look, preview, listen w/o pcm48).
- Review rounds @f7d04812d and @e425fa4f0 addressed (B1-B3, packets 1024, honest claims, nits).

## Next step
- Owner review; merge into sp4c-edit-breadth (not done here).

## Blockers/questions
- None.

## Last verification
- Merged home/sp4c-edit-breadth again (clean; no fin-node Rust changed, addon not rebuilt).
- vitest: media-table-memory (23) + media frames/listen/pcm/pools/probe-deep/probe-worker/proxy/
  render-kind/render-rpc/thumbs/wave/look*/preview-frames + test/jobs: 47 files, 655 pass, 2 skipped.
- Reviewer's interview scenarios (8 GiB, 2,048 MiB): render 1,631; listen 559/739/842/1,357 MiB.
- apps/finisherd tsc clean. No Rust changed.

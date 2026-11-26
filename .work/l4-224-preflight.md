# l4-224-preflight (#224 owner decision 2026-11-26: refuse before the job)

## Goal
Media jobs whose sources' sample tables need more memory than the job's rule allows on this
host fail before the worker gets them: MEDIA_LIMIT {limit: memory, needed, allowed, asset?}.

## Status
- Engine: KindSpec.memoryCheck at dispatch and after prepare (when extra); cause memory, never retried.
- Estimate: media/table-memory.ts (render phases as a max); pools: media/audio-readers.ts (sounding
  tracks, 1 s block release); prepared sources: media/prepared-tables.ts (look, preview, listen w/o pcm48).
- Review rounds @f7d04812d, @e425fa4f0 and @6153dc8cb addressed.

## Next step
- Owner review; merge into sp4c-edit-breadth (not done here).

## Blockers/questions
- None.

## Last verification
- vitest media-table-memory (24) + media-listen: 32 pass; earlier round: 47 media/jobs files, 655 pass.
- Frame-aligned interview, asset on A1+A2 (8 GiB, 2,048): render 1,631 at every jump rate; listen
  687 / 1,305 / 1,717 run, 2,232 (every cut random, no pcm48 entry) refused.
- apps/finisherd tsc clean. No Rust changed.

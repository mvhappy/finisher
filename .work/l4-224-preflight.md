# l4-224-preflight (#224 owner decision 2026-11-26: refuse before the job)

## Goal
Media jobs whose sources' sample tables need more memory than the job's rule allows on this
host fail before the worker gets them: MEDIA_LIMIT {limit: memory, needed, allowed, asset?}.

## Status
- Engine: KindSpec.memoryCheck asked at dispatch and after prepare (with extra); cause memory, never retried.
- Estimate: media/table-memory.ts; mix pools: media/audio-readers.ts; look/preview sources: media/look-tables.ts.
- Kinds: proxy, thumbs, frames, probeDeep, pcm, waveform, listen, render, look, previewFrames.
- Review round (Opus, @f7d04812d) addressed: cap-aware message, listen/render pools, look+preview
  after prepare, frame budget, 480-sample packets, CONTENT_FAILURES, wave best effort, spec 5/6.

## Next step
- Owner review; merge into sp4c-edit-breadth (not done here).

## Blockers/questions
- None.

## Last verification
- Merged home/sp4c-edit-breadth (clean); fin-node test build rebuilt after it.
- vitest: media-table-memory (19) + media frames/listen/pcm/pools/probe-deep/probe-worker/proxy/
  render-kind/render-rpc/thumbs/wave/look*/preview-frames + test/jobs: 47 files, 650 pass, 2 skipped,
  then 1 fix (look-tables best effort) and those 3 files re-run green.
- apps/finisherd tsc clean. No Rust changed this round (clippy fin-probe clean last round).

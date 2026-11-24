# fu-654-input-seam

## Goal
#654: job-input seam residuals (arch D38): lifecycle tests, host-only `expect`/`hydrate` in
library-file worker params, small review points. Branch off `sp4c-edit-breadth`; not merged here.

## Status
- Tests added in `apps/finisherd/test/jobs-materialiser.test.ts` (cancel in prepare, crash
  between collect and onSucceeded, real `media.pcm` start line, look/preview roots).
- `ProxyLibraryFile.expect` optional (host-only, required at submit); `workerLibraryFile` strips
  root, expect, hydrate.
- Look and preview bind under the roots `prepareMediaJob` resolved under.
- Render: dropped `render_inputs.rs`'s second fingerprint check (the materialiser's stays).

## Next step
- Hand back to the coordinator for review and the merge into `sp4c-edit-breadth`.

## Blockers/questions
- Unmapped library still reports `FILE_NOT_FOUND`: which code (owner decision)?
- Replay's dir inputs: checked at bind, opened by path (left: needs a confined opener).

## Last verification (2026-11-24)
- vitest jobs-materialiser 13/13; media-pcm, media-proxy, media-render-kind, media-look-kind,
  media-look-proxy, preview-frames, library/kinds green (GPU tests pass alone; media-look: #655).
- cargo: fin-media proxy+no_host_paths, fin-node render_prepare+media_content_identity,
  fin-workers media_pcm+media_proxy; clippy fin-media/fin-node/fin-workers; tsc; regen gates.

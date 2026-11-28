# sbx-189-macos-worker

## Goal
#189: the macOS `worker` row of `READY`, with per-job grants (Fable 2026-11-28: no H3 residual, no sandbox extensions).

## Status
- Done: VT + AudioToolbox services, IOSurface, helper literals; perJobGrants on macOS (warm dir, job dir moved in, per-project key); warm_landlock.rs + warm-sandbox.test.ts on macOS; svg peak hook fix; spec 5 §6.3 residue stance, spec 7 §25.4.
- READY row NOT committed (row edit reverted; re-add: status.rs row + doc, tests/status.rs, sandbox-status.test.ts mirror, e2e sandbox.mjs "linux||darwin -> {}").

## Next step
- Debug the stall with the row forced + warm on: e2e preview's proxy540 stays queued (attempts 0); media-look-proxy "the job's pins end with the job" times out (180 s).
- Find the ~1.3 s first-GPU cost under the profile (needs Metal cache rw at $DARWIN_USER_CACHE_DIR/com.apple.metal + read of its parent AND an unidentified mach service; named candidates don't complete it, some hang the worker).
- Re-run #810 budgets at load < 2 once fixed (scrub p95 1.3-1.9 s with the row vs 46 ms).

## Blockers/questions
- Owner: a Metal cache the user's confined workers share (rw), or a Finisher-owned one if Metal can be pointed at it without private interfaces.

## Last verification (2026-11-28, macOS 27, M4; row forced)
- fin-sandbox 161; fin-workers host_sandbox 6, self_sandbox_macos 9, warm_landlock 2; clippy clean.
- 90-file job/media/warm/helper/sandbox: 1232 passed, 4 failed (#868 x3, media-look-proxy pins timeout).
- e2e: look, proxy, render, listen, layers, reel, sandbox pass; preview fails (proxy540 queued).

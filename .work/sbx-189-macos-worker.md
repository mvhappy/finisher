# sbx-189-macos-worker

## Goal
#189: the macOS `worker` row of `READY`, with per-job grants (Fable 2026-11-28: no H3 residual, no sandbox extensions).

## Status
- Done: VT + AudioToolbox services, IOSurface, helper literals; perJobGrants on macOS (warm dir, job dir moved in, per-project key); warm_landlock.rs + warm-sandbox.test.ts on macOS; svg peak hook fix; spec 5 §6.3 residue stance, spec 7 §25.4.
- READY row NOT committed (row edit reverted; re-add: status.rs row + doc, tests/status.rs, sandbox-status.test.ts mirror, e2e sandbox.mjs "linux||darwin -> {}").

## Next step
- Stall: reproduced at load 35-55 with jobs.workers on the timeout: proxy540 dispatched, its confined worker alive but not through start-up in 120 s (dirhelper retries). Not starvation; goes with the Metal fix.
- Metal: found: mach com.apple.bsd.dirhelper (confstr DARWIN_USER_CACHE_DIR) + rw $DARWIN_USER_CACHE_DIR/com.apple.metal + read its parent: 106 ms cold confined. No public env relocates the cache; no per-binary subfolder under com.apple.metal (two shared folders). Decision (judge c13290): (d) tried and failed (read-only ~4x unconfined: Metal writes its index on use; also metalfe, gpuarchiver); (a) written as 7C plan Task 21; orch takes (b) to the owner. Warm scrub p95 (#810) not measured: host load 35-55.
- Re-run #810 budgets at load < 2 once fixed (scrub p95 1.3-1.9 s with the row vs 46 ms).

## Blockers/questions
- Owner: a Metal cache the user's confined workers share (rw), or a Finisher-owned one if Metal can be pointed at it without private interfaces.

## Last verification (2026-11-28, macOS 27, M4; row forced)
- fin-sandbox 161; fin-workers host_sandbox 6, self_sandbox_macos 9, warm_landlock 2; clippy clean.
- 90-file job/media/warm/helper/sandbox: 1232 passed, 4 failed (#868 x3, media-look-proxy pins timeout).
- e2e: look, proxy, render, listen, layers, reel, sandbox pass; preview fails (proxy540 queued).

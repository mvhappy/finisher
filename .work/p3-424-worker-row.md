# p3-424-worker-row

## Goal
#424: the worker row on Linux (owner 2026-11-23, option 1).

## Status
- READY has (Worker, Linux). An auto GPU that gives no device falls back to the software
  adapter (softwareFallback). Suites follow the host mechanism. Spec 6 and spec 7 §25 updated.
- Re-review 2: Codex refused (usage limit), so did the Fable fallback account (weekly limit);
  reviewed by a fresh-context Fable subagent. No blockers; its two should-fix points are fixed
  (1d8417bed).

## Next step
- Land and close #424.

## Blockers/questions
- None. Gates fail on integration too: RUSTSEC-2026-0592 (url 2.5.8, #504).

## Last verification
- 1d8417bed: media_sandbox 11 (FIN_GPU=software FIN_REQUIRE_GPU=1 FIN_REQUIRE_LANDLOCK=1);
  e2e look pass; clippy fin-workers clean but #512; gates 49/50 (advisory above).
- At e98a4f92b + fixes: fin-sandbox, fin-compositor, host_sandbox 7, vitest 402 + warm-sandbox,
  e2e auth/sandbox/look pass.

# fu-228-ort-nuget

## Goal
#228 (speech-models `speech` job): `scripts/fetch-onnxruntime.mjs` falls back to NuGet's `Microsoft.ML.OnnxRuntime` 1.31.0 after GitHub (404 since 2026-11-26, #791) and the LAN-only forge backup, so GitHub CI can fetch the runtime. Orch decision: option A.

## Status
- NuGet source, pin `nuget` block, pin gate, tests, workflow step name and plan Decision 12 note: done.
- Security review CLEAN; its optional findings (notice caps, redirect checks, NuGet tests, notices doc) applied.
- darwin-arm64 stays refused (`nuget.refused`): NuGet's osx-arm64 dylib is not the pinned build.

## Next step
- Lane b reviews; then land (not submitted to the land queue).
- After landing: a green `speech` job on GitHub CI for #228.

## Blockers/questions
- none

## Last verification
- 2026-11-29 (tip merged with sp4c-edit-breadth): script tests 73 passed; `node scripts/gates.mjs` all 60 passed.
- 2026-11-29: live `--platform linux-x64`, no backup: NuGet served from api.nuget.org, lib SHA-256 = libSha256.

# fu-870-win-shortpath

## Goal
Windows CI `media_sandbox_windows` green (#870): `SHM_REFUSED … jobs\job-…: Access is denied`.

## Status
- Root cause (CI run 47142904866 @96c532362, step-named message): in the container the job dir
  opens, but GetFinalPathNameByHandleW(FILE_NAME_NORMALIZED) on it is refused on GitHub's runner,
  long paths too; p3b's PC answers it. 8.3 was not the cause.
- e0a0c2eac: hook `deny_normalized_final_path` + test
  `a_refused_normalised_final_path_still_anchors_and_checks` (anchor_windows.rs): expect FAIL.
- c4b6ff810: fin-shm `final_path` falls back to FILE_NAME_OPENED on ERROR_ACCESS_DENIED only
  (as fin-library leaf.rs `dos_path`); 8.3 hint removed.
- Harness long temp kept: fin-library refuses an alias spelling by design (source_windows.rs:216);
  production hands long paths (main.ts:133, vetted.ts:405, open-project.ts:138, registry.ts:353).

## Next step
- p3b runs C (e0a0c2eac, expect fail) / D (c4b6ff810, green) - lane-msg 21457, results on #870.
- Ask L3 to have orch re-push c4b6ff810 (or later head) to PR #2; read ci (windows-2025).
- Re-run gates on pc-worker (claude-m) at the final head; then remove ~/.cache/fin-targets/l3-870.

## Blockers/questions
- If the runner also refuses FILE_NAME_OPENED, the error now names both queries' failures.

## Last verification
- fin-shm: clippy windows-gnu + linux clean, Linux tests 85 passed (c4b6ff810)
- pnpm gates @96c532362: 66/66 (pc-worker); fin-workers clippy windows clean on p3b @088ddc6cb
- PR #2 @96c5323: ci (macos-15) self_sandbox_macos GPU_UNAVAILABLE (no Metal) + VideoToolbox ENCODE_FAILED: GitHub runner limits, not #870 (orch, 21536)

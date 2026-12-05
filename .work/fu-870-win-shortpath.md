# fu-870-win-shortpath

## Goal
Windows CI `media_sandbox_windows` green (#870): `SHM_REFUSED … jobs\job-…: Access is denied`.

## Status
- CI 47194406821 @e698eb9: c4b6ff810's FILE_NAME_OPENED fallback not enough: the runner's
  container refuses both VOLUME_NAME_DOS queries (normalised and opened). Fable: the shared
  step is the mount manager's DOS name.
- 64ca98752 (red): hook levels `DenyFinalPath` (+ env FIN_SHM_TEST_DENY_FINAL_PATH for a worker
  in a real container, fin-workers test-hooks enables fin-shm/test-hooks), `deny_dos_device_query`;
  anchor_windows: DOS refused still anchors/checks; all refused names every step.
- Fix (open/windows/final_path.rs): DOS normalised/opened, then NT normalised/opened mapped to the
  one drive letter whose QueryDosDeviceW device prefixes it (whole components); no letter = Link;
  total failure reports every step + opened/GUID, opened/NONE, drives.
- Codex review (3): a letter counts only for a whole device (no raw folder target); no letter
  with a failed lookup keeps that failure; test also with only opened/NT answered. Fixed;
  re-check: all resolved, nit (partial-scan wording) fixed in 012d940ab.

- 6b8de04d0: QueryDosDevice refused in AppContainer (p3b 21869) -> anchor::record learns
  letter->device (+serial), one-to-one, only on lookup refusal (Fable).
- fin-library leaf (contained source open): DOS refused -> NT path under the requested volume
  part, remainder compared (Fable option C; gives up the cross-volume identical-remainder case,
  documented in leaf.rs step 3).

## Next step
- p3b on Windows 11 at the head: fin-shm anchor_windows + lib final_path/learned; fin-library
  open_contained_windows + leaf unit tests; fin-workers media_sandbox_windows 3/3; clippy.
- Codex review 6aeef900d..a68fc9ad7: blocker (first record learns a cross-volume link) -> system
  directory vouches; leaf docs precise; volume-GUID refused; wording nit. Re-check: all resolved.
- orch re-pushes the head to PR #2; read ci (windows-2025).
- Gates at the final head; then remove ~/.cache/fin-targets/l3-870.

## Blockers/questions
- If the runner refuses the NT query or QueryDosDeviceW too, the message says which; then the
  host must hand the worker the job root's NT path (protocol change, Fable).

## Last verification
- fin-shm: clippy windows-gnu (lib; all targets + test-hooks) and linux clean; Linux tests 85 passed
- fin-workers + fin-shm clippy linux all targets clean
- Other ci (windows-2025) failures @e698eb9 outside #870 (fin-store lease timing, cli_render,
  acl_broker DACL ID flags, host_common close_group): reported to orch (21831)

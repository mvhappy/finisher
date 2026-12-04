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

## Next step
- p3b on Windows 11: fin-shm anchor_windows at 64ca98752 (expect 3 FAIL) and at the head
  (green, + `final_path` unit tests); fin-workers media_sandbox_windows 3/3 (the new
  `..._dos_volume_name_is_refused` proves QueryDosDeviceW works inside a real container);
  fin-workers clippy windows.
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

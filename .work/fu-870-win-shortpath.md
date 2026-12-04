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
- Read PR #2 ci (windows-2025) on d4990bcc1 (orch re-pushed 21897); ubuntu failed there only
  on fin-errors raised (hook env name had no not_codes row), fixed at the head.
- If green: Codex check of the commits after d08b298ce (test-only), gates at the head, land via
  queue; remove ~/.cache/fin-targets/l3-870.

## Blockers/questions
- If the runner refuses the NT query or QueryDosDeviceW too, the message says which; then the
  host must hand the worker the job root's NT path (protocol change, Fable).

## Last verification
- p3b Windows 11 @d08b298ce: fin-shm anchor_windows 14/14, lib final_path+learned 10/10,
  fin-library leaf 3/3, media_sandbox_windows 3/3 (real container, DOS refused), clippy clean;
  @77e992991 open_contained_windows 9/9 (case test SKIPPED: names of another case collide here,
  also failed at merge base 029df502c).
- Linux + windows-gnu clippy fin-shm, fin-library clean @77e992991; fin-errors raised 4/4 at head.

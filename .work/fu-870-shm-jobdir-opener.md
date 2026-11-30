# fu-870-shm-jobdir-opener

## Goal
#870: a media worker in the Windows `worker` AppContainer opens its own job's files and its
granted sources (originals, library files, cache entries).

## Status
- fin-shm: job-dir anchor (`anchor.rs`); a read with no anchor (the walk's own lookup) that the
  container's walk is refused opens by full path; every final path exact past the volume.
- fin-library: contained `open_for_read` opens by full path (`leaf.rs`); a case-only final path
  needs the binding's file id.
- finisherd: server data is `canonicalServerData` (Windows `realpathSync.native`) at start; the
  pipe name keeps the given spelling.
- fin-sandbox: `AclGrant.inherit`; fin-workers `Granted` passes it; media_sandbox not ignored.
- cd0b6cec9's FILE_NAME_OPENED case rule was wrong (PC run below); replaced by the exact compare.

## Next step
- Land: land submit (land-check runs in it). Optionals 1, 4, 5 applied; 2 and 3 rejected (PR note:
  2's serve() effect is observable only on Windows; 3's realpathSync calls resolve links off Windows).
- Plugins: SDK `create_output` in `out/` still walks from the volume root (no anchor): check on
  Windows before filing.

## Blockers/questions
- None.

## Last verification
- PC at b53632b9f (p3b c-msg): all pass, no SKIPs, 0 ignored. After the split: fin-shm clippy
  linux + x86_64-pc-windows-msvc -D warnings clean, fmt clean (rename.rs is a move, unchanged).
- PC at cd0b6cec9 (p3b, no SKIPs): fin-library 4/0, 8/0, 5/0; fin-shm anchor 9/0, confined
  6/0, refusals 15/0, contained_read 6/1 (`a_path_spelled_in_another_case_opens`: a plain open's
  FILE_NAME_OPENED is the on-disk case); media_sandbox_windows 1/0 with FIN_REQUIRE_GPU=1.
- Linux at 71b5fc0e1: fin-shm/fin-library/fin-sandbox 389/0; clippy linux + windows-msvc clean;
  fmt clean; finisherd vitest (canonical, pipe, server, settings, jobs-rpc) 45/0, 8 skipped; gates 60/60.

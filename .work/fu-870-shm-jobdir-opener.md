# fu-870-shm-jobdir-opener

## Goal
#870: a media worker in the Windows `worker` AppContainer opens its own job's files and its
granted sources (originals, library files, cache entries).

## Status
- fin-shm: job-dir anchor (`open/windows/anchor.rs`); a read with no anchor that the container's
  walk is refused opens by full path (`anchor::by_full_path`), same leaf and final-path checks.
- fin-library: `open_for_read` in a container refused its root opens the file by full path
  (`open/windows/leaf.rs`): leaf as itself, then for data, same id, exact final path, facts.
- fin-sandbox: `AclGrant.inherit`, `TRAVERSE` job-dir row; finisherd `grantTable` passes inherit.
- Specs: sp6 §3.4 as-built line, sp7 "The job host".
- Review fixes: fin-shm final path exact past the volume, or case-only when `FILE_NAME_OPENED`
  keeps the requested spelling (`spelling.rs`); full-path read only with no anchor on the path;
  fin-library case-only final path needs the binding's file id; leaf doc no longer claims volume.
- PC run of 8801f9fa08: anchor_windows 8/0, commit_confined 6/0, refusals 15/0; media_sandbox
  failed only on the clip original (fin-library root open denied): fixed by the leaf open.

## Next step
- PC rerun (l4-189 merged in via sp4c-edit-breadth): `cargo test -p fin-shm --test anchor_windows --test
  contained_read_windows --test refusals --test commit_confined_windows`, `cargo test -p
  fin-library --test open_contained_windows --test open_windows --test open_absolute`, then
  `cargo test --release -p fin-workers --features test-hooks --test media_sandbox_windows` (no longer ignored).
  New PC-only checks: case tests (`a_path_spelled_in_another_case_opens` proves the
  FILE_NAME_OPENED assumption; SKIP lines if fsutil setCaseSensitiveInfo is missing), swap
  between the leaf opens, anchor gating (icacls deny).
- Plugins: SDK `checked_open` reads now take the full-path read; its `create_output` in `out/`
  still walks from the volume root (no anchor): check on Windows before filing.

## Blockers/questions
- None.

## Last verification
- 2026-11-29 after merge (Linux): 389 passed; clippy linux + windows-msvc clean; fmt clean;
  fin-workers windows `cargo check --tests` blocked by C deps (thorvg, dav1d) on Linux.
- 2026-11-29 (Linux): cargo test -p fin-shm -p fin-library -p fin-sandbox 388 passed; clippy
  -D warnings linux and x86_64-pc-windows-msvc (CARGO_FEATURE_PURE=1); fmt clean; gates 60/60.

# Validation runs owed on macOS

Runs owed on the Mac (Apple silicon), from closed Gitea issues (`was #N`). The macOS minimum is macOS 26 (D31): a row that named macOS 14 now means macOS 26 (the owner's 2026-11-22 decision lets macOS 27 qualify `READY` rows). Each row only asks to run or check something; a failure found gets its own fix. Re-check a row first: a later round may have covered it. Rows that need more than one host are in `cross-host-test-runs.md`.

## Validation backlog

- [ ] 4A: on an SMB share (macOS has no `AT_STATX_FORCE_SYNC`), does the lease probe read a client-set mtime, and so mis-order claims under skew? Adjust `fsio::modified_on_server` if so (was #235).
- [ ] 4A: copy mount-root rules under `/Volumes`: a copy opened there is refused as `PROJECT_COPY`, and an unmounted original is handled; spec 4 §3.13 item 10 (was #40).
- [ ] 5B: with the application firewall on (owner, 2026-11-18: turn it on, record, restore it), the prompt at the first non-loopback listen and whether a signed build avoids it; spec 5 §5.11 (was #235).
- [ ] 5D: an iCloud Drive folder with evicted files (`brctl evict`) and a dataless directory in a library: after scan and probe every item stays evicted, no download shows in the activity view, and the catalog shows `cloudOnly`; an unmounted `hdiutil` image shows offline with nothing missing; spec 5 §7.7 (was #235).
- [ ] 5D: `library-budget.ts --cold` (needs `purge`, so root) and the `FIN_TEST_SHARE` figures; write them, and the warm figures of 2026-11-19 (five-library search first page 134–136 ms), into spec 5 §7.8 (was #235).
- [ ] 6D: matte H.264 4:0:0 through VideoToolbox; no test drives it yet (was #235).
- [ ] 6D: Landlock-equivalent grant tests for the new asset kinds (image, SVG, Lottie template, LUT, matte) once 7C's macOS profile is `READY` (was #235).
- [ ] 7B Task 14 Step 2: a real model run (an OpenRouter key or a local model server) and a second device (was #235).
- [ ] 7C Task 16 on macOS 26: the `hook` row on (full suites, the `scripts/e2e/hooks.mjs` launcher assertion, a fin-hook-under-Seatbelt case), then `READY` and spec 7 §25.3; the owner's answer on making `hook` mandatory (was #235).
- [ ] 8A Task 15: the macOS 26 run, and a registry on a NAS share and on a synced folder (`FIN_TEST_SHARE`, `FIN_TEST_SHARE_DIR`); spec 8 §23.5 (was #235).
- [ ] 8B Task 19: row 6 with a person at the console (Terminal without Full Disk Access, a plugin reading the Documents folder; record the prompt and the app it names; again after Task 16); row 8 after Task 16; a successful IPv6-only fetch. Owner questions: a package's symlink that points out is followed under `--plugin-dir` (the store refuses it); does the 150 ms cold-start budget apply to the first launch after install (one took 263 ms) (was #235).
- [ ] 8C Batch H: ONNX Runtime loading, the tests and e2e (was #235).
- [ ] `FIN_MEDIA_FIXTURES` cache: add `screen-recording.mp4`, `edit-list-export.mp4`, `video/vp9.webm`, `prores-422.mov`, `prores-4444.mov` and the `audio/` files (was #235).

# e-823-macos: #823 (6E T22) performance and cross-platform validation

## Goal
- Lane e holds #823 whole (all OS legs). Post every row's numbers on #823; fix in branch what a row finds in code it touches.

## Status
- Earlier results, don't redo: macOS rows 0, 2, 3, 5, 8, 9 (11371); Windows rows (11430); Linux rows 0, 2 (21715), 1, 3, 5, 6, 7, 8 (11899, 11920).
- Done today, macOS: row 1 green (22586); row 6 cross-decodes within T5 (Mac/Win/Linux sets, 22586, 22594, 22580); row 2 VT 1080p 3.94x miss -> owner (c)+(a): §14 v1 >= 3.9x + plan Task 36 / #1113 (0d49b6780); #189 recheck green (#189 22662).
- Done, macOS row 4 (22744): reference_render --decoders platform (5b52adada); iPhone HEVC HLG per-frame T5: master 1080p/2160p all pass; av1-web 17 frames below (9-47, SSIM .966-.970; worker verify checks first/last only); social-9x16 7 frames (0-6, keyframe ramp, apple/encode.rs:304). VT AV1 on M4 decodes all three av1-web sets = dav1d. With audio (22782) T5 unchanged.
- #1114 fixed in branch (merge 3628ca384): AudioToolbox AAC decode depends on caller stack phase; each decoder now runs on its own thread (toolbox_thread.rs); the earlier "UAF fix" reverted (wrong). Close #1114 after landing, citing the land merge.
- mixDigest pinned for Linux x86_64, macOS arm64, Windows x64 (be5be01e9).
- Running: t3code child "e child: #823 row 1 Linux" (unit e823-row1b, split per stage, nextest; queued in heavy since 00:56 CET; scratch branch e-823-row1-linux, delete after). Stage 11 (nextest --workspace) green 06:00-06:55 CET: 9510 passed, 0 failed, 23 skipped; the earlier lease_store_branch failure did not recur after L4 freed t3code /dev/shm (tests had fallen back to fsync on disk). Doctests and later stages queued. Post its table on #823.
- Linux row 2 done (23085): iGPU 1.04x vs >= 1.5x, profiled (CPU/GPU serialized per frame), spec §14 note added; owner question 23086 (rec: hold v1, fix via Task 36 + render-thread pipelining, re-measure on the iGPU host). e-gpu-pci-row (narrow sandbox fix, c3e9657f9) lands first: NOT queued, the pc-worker child's land submit was denied by its permission classifier (orch 23119); worktree e-gpu-pci-gates on pc-worker left for the submit.
- Linux row 6 done (23092): Mac and Windows av1-web decode on Linux, 0 below T5; H.264 n/a on Linux by design. Row 6 complete.
- #1113 (Task 36) claimed (orch 23230): Opus child on t3code 'e impl: #1113 GPU NV12 conversion and pad for exports', branch e-1113-gpu-nv12 stacked on e-823-macos; then Task 37 (#1115), re-measure row 2 on worker2 from its tarball.

## Next step
1. Row 2 owner decision applied (spec §14 v1 >= 1.0x Linux iGPU; plan Task 37 pipelining). Post the record on #823.
2. Merged integration d5334e594 into e-823-macos (58385d7e1); Neon xhigh review running on pc-worker ('e review (neon): e-823-macos combined diff'; owner 23255). Land e-gpu-pci-row first (review findings fixed, full gates merged with integration), then e-823-macos (merge integration first: branch predates fu-831, no Windows build; Mac: full fin-codecs/fin-workers suites + clippy once on the merged head): full gates on branch+integration, review combined diff, `land submit --lane e --task 823`.

## Blockers/questions
- Owner: allow a build-host child to run `land submit --lane e` for e-gpu-pci-row (denied by its classifier).
- Owed, no host/owner: D31-minimum row; row 10 owner uploads + Safari; row 4 VFR/edit-listed owner fixtures; row 11 CI; Linux row 8 SMB.

## Last verification
- 2026-12-04 22:45 CET Mac at 726d0a322: clippy fin-codecs+fin-workers clean; fin-codecs 382/0/3ign; fin-workers (SERVER=1) 634/0/5ign; pnpm gates 65/65 (check-test-waits fixed 726d0a322). AT decoder thread +3.7 us/packet. FIN_REQUIRE_MEDIA=1 rerun pending.

# e-823-macos: #823 (6E T22) performance and cross-platform validation

## Goal
- Lane e holds #823 whole (all OS legs). Post every row's numbers on #823; fix in branch what a row finds in code it touches.

## Status
- Earlier results, don't redo: macOS rows 0, 2, 3, 5, 8, 9 (11371); Windows rows (11430); Linux rows 0, 2 (21715), 1, 3, 5, 6, 7, 8 (11899, 11920).
- Done today, macOS: row 1 green (22586); row 6 cross-decodes within T5 (Mac/Win/Linux sets, 22586, 22594, 22580); row 2 VT 1080p 3.94x miss -> owner (c)+(a): §14 v1 >= 3.9x + plan Task 36 / #1113 (0d49b6780); #189 recheck green (#189 22662).
- Done, macOS row 4 (22744): reference_render --decoders platform (5b52adada); iPhone HEVC HLG per-frame T5: master 1080p/2160p all pass; av1-web 17 frames below (9-47, SSIM .966-.970; worker verify checks first/last only); social-9x16 7 frames (0-6, keyframe ramp, apple/encode.rs:304). VT AV1 on M4 decodes all three av1-web sets = dav1d. With audio (22782) T5 unchanged.
- #1114 fixed in branch (merge 3628ca384): AudioToolbox AAC decode depends on caller stack phase; each decoder now runs on its own thread (toolbox_thread.rs); the earlier "UAF fix" reverted (wrong). Close #1114 after landing, citing the land merge.
- mixDigest pinned for Linux x86_64, macOS arm64, Windows x64 (be5be01e9).
- Running: t3code child "e child: #823 row 1 Linux" (unit e823-row1b, split per stage, nextest; queued in heavy since 00:56 CET; scratch branch e-823-row1-linux, delete after). One failure so far to triage: lease_store_branch::review_fixes::a_server_writing_only_a_side_branch_still_compacts_it. Post its table on #823.
- Row 2 first try picked llvmpipe (sandbox refused PCI sysfs). Narrow fix on its own branch e-gpu-pci-row (reviews done, gates running on pc-worker, lands first). Measure build e-823-measure 32e353a67 installed in e-823-run; caps gpu UHD 630 software:false.
- worker2 iGPU (UHD 630, `sg render -c`) = Linux row 2 GPU-reference host; run worktree ~/.t3/worktrees/finisher/e-823-run (detached 32e353a67), fonts ~/.cache/fin-fonts-e823; row 0 slowest-class host. Harnesses in archive/sp6/.

## Next step
1. Row 2 running on worker2 (user unit e823-row2, started 02:52 CET: reel x3 then encoder-alone x3; log archive/sp6/6e22t-measure.log, /tmp/e22r/reel.log). Then post by role, update §14 SVT-AV1 provisional figure.
2. Row 6 remaining: Linux decodes the Mac zip (worker2, reference_render from the tarball). Windows MF AV1 done (22841).
3. Land e-gpu-pci-row first (review findings fixed, full gates merged with integration), then e-823-macos (merge integration first: branch predates fu-831, no Windows build; Mac: full fin-codecs/fin-workers suites + clippy once on the merged head): full gates on branch+integration, review combined diff, `land submit --lane e --task 823`.

## Blockers/questions
- Owed, no host/owner: D31-minimum row; row 10 owner uploads + Safari; row 4 VFR/edit-listed owner fixtures; row 11 CI; Linux row 8 SMB.

## Last verification
- 2026-12-04 22:45 CET Mac at 726d0a322: clippy fin-codecs+fin-workers clean; fin-codecs 382/0/3ign; fin-workers (SERVER=1) 634/0/5ign; pnpm gates 65/65 (check-test-waits fixed 726d0a322). AT decoder thread +3.7 us/packet. FIN_REQUIRE_MEDIA=1 rerun pending.

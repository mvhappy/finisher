# e-823-macos: #823 (6E T22) performance and cross-platform validation

## Goal
- Lane e holds #823 whole (all OS legs; l2 released it 2026-12-04). Post every row's numbers on #823; no code change expected unless a row finds a defect.

## Status
- Done (macOS): 7d70e2e12 verified on a real M4 Mac (#823 comment 22358): self_sandbox_macos 11/11 on hardware and with FIN_TEST_MAC_VM=1.
- Done (all OSes): row 6 mixDigest equal on Windows, macOS and Linux (f4636d18…, comments 11371, 11430, 22443). To do in this branch: media_render_a1.rs `mix_digest_equal_for_pcm_sources` pins only LINUX_X86_64 and its doc says "Task 22 records it on the other OSes"; record that macOS arm64 and Windows x64 give the same value (one pin for all three).
- Earlier results, don't redo: macOS rows 0, 2, 3, 5, 6 (Mac side), 8, 9 (11371, row 8 fixed by ca5c31f5c); Windows rows (11430); Linux rows 0, 2 (21715), 1, 3, 5, 6, 7, 8 (11899, 11920).
- Row 1 at d63d8ef60 on the Mac: full suites running under heavy (cargo test --workspace, pnpm test, gates, e2e) with FIN_REQUIRE_SERVER=1 FIN_REQUIRE_PLATFORM_CODECS=1. Logs: path in the relaunch message.
- Row 6 harness for the Mac side is written (path in the relaunch message): clips-only 10 s 1920x1080 project, av1-web + master-16x9-1080p + social-9x16-1080p, each T5-checked with reference_render --export and kept with its aside-<name>/ and report.

## Next step
0. Row 1 cargo (done 13:45): 9181 passed; 299 failed, all in `-p fin --test all`, a harness fault (cargo ran before fin-node was built: "no fin-node binary"). Rerun `-p fin --test all` with FIN_REQUIRE_SERVER=1 after `pnpm --filter @finisher/fin-node build`; vitest, gates, e2e logs follow.
1. Read row 1's remaining logs; compare failures with lane A's macOS run (11371) and the triage table (11685); post on #823; check each failure against open issues (#798, #845, #846, #849, #850) before filing.
2. Run the row 6 harness on the Mac under heavy (TMPDIR short, CARGO_TARGET_DIR of lane e); zip the out dir and post it on #823; tell p3b (Windows decodes the Mac H.264 + av1-web files).
3. Decode p3b's Windows cross files (#823 comment 22435, built at 0608dfe04 = d63d8ef60 + a Windows build fix; zip already downloaded, path in the relaunch message; its entries use backslash paths and carry no originals, so ask p3b for a.mp4/b.mp4/tone.wav or regenerate them, and rebind inputs.local.json) and l2's Linux av1-web (location in l2's lane-msg 22363 on #833) on the Mac with reference_render --export; post the table.

## Blockers/questions
- Owed outside this Mac: Linux row 2 on a real-GPU host (Intel iGPU); row 0 on the slowest host; the D31-minimum row (no host); Windows row 2 (bench not idle); row 10 owner uploads and Safari playback; row 4 VFR/edit-listed owner fixtures and the per-frame distribution (oracle reads originals software-only); row 11 CI.
- Recheck stale macOS rows: row 2 was measured at ca7a9f8e1 (VT 1080p 4.23× vs ≥ 4×, 6 % margin); remeasure at head if the pipeline changed.

## Last verification
- 2026-12-04 13:10 CET: cargo test -p fin-workers --test all self_sandbox_macos:: 11/11, and 11/11 with FIN_TEST_MAC_VM=1, at d63d8ef60.

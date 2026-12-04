# e-823-macos: #823 (6E T22) performance and cross-platform validation

## Goal
- Lane e holds #823 whole (all OS legs; l2 released it 2026-12-04). Post every row's numbers on #823; no code change expected unless a row finds a defect.

## Status
- Done (macOS): 7d70e2e12 verified on a real M4 Mac (#823 comment 22358): self_sandbox_macos 11/11 on hardware and with FIN_TEST_MAC_VM=1.
- Done (all OSes): row 6 mixDigest equal on Windows, macOS and Linux (f4636d18…); pinned for all three in be5be01e9 (verify on Linux in the row 1 child; land with the row results).
- Earlier results, don't redo: macOS rows 0, 2, 3, 5, 6 (Mac side), 8, 9 (11371, row 8 fixed by ca5c31f5c); Windows rows (11430); Linux rows 0, 2 (21715), 1, 3, 5, 6, 7, 8 (11899, 11920).
- Row 1 at d63d8ef60 on the Mac, first pass posted (#823 comment 22463): gates 66/66; cargo all green but `fin --test all` (harness: run before fin-node build); vitest 1 failure (plugin-sdk analyzer.test.ts "no progress after the job has ended", ticks 2 < 3); e2e green through workspace, preview setup failed (wasm-bindgen 0.2.129 missing in the target dir), later scenarios unrun. Logs: path in the relaunch message.
- Row 6 harness for the Mac side is written (path in the relaunch message): clips-only 10 s 1920x1080 project, av1-web + master-16x9-1080p + social-9x16-1080p, each T5-checked with reference_render --export and kept with its aside-<name>/ and report.

- Relaunched 2026-12-04 14:35 on worker2 (no heavy builds here; no SSH key to t3code/pc-worker: use T3 children). Mac back 17:2x CET, linked full-access.
- Running: child thread on olhapi-t3code "e child: #823 row 1 Linux" (heavy queue ate 2x2 h; 20:15 restarted as systemd user unit e823-row1; row 1 at a3fe80231, CARGO_TARGET_DIR ~/.cache/fin-targets/lane-e there, logs ~/archive-e/823-row1/; scratch branch e-823-row1-linux, delete after). Post its table on #823.
- Done (macOS, comment 22586, at c3eb665f5): row 1 green (fin --test all 563/563, e2e 28/28, analyzer fix c4a472812 5/5 alone, mixDigest pin passes); row 6 Mac set (zip on 22586) + Windows and Linux sets decoded on the Mac, all within T5. Mac target dir /Volumes/Storage/Projects/finisher-targets/lane-e (67 GB) kept.
- Done (macOS, 22661 + #189 22662, at f2010f5bf): row 2 VT 1080p 3.94x MISS (>= 4x; same at ca7a9f8e1, composite-bound) -> owner chose (c)+(a): §14 v1 >= 3.9x note + plan Task 36 / #1113 GPU NV12 (0d49b6780); VT 2160p 1.58x, SVT-AV1 3.38x pass; #189 macOS recheck all green (fin-sandbox 193/193, sandbox:suite 0 uncontrolled, e2e hooks PASS, self_sandbox_macos 11/11 + VM).
- Running: Mac child 'e child: #823 row 4 platform-decoder oracle' (branch e-823-row4: reference_render --decoders platform; row 4 HEVC distribution; row 6 VT AV1 decodes). Merge e-823-row4 into this branch after review.
- Row 6 owed: Linux decodes the Mac zip (t3code child after row 1); Windows decoded it: all within T5 (p3b, 22594 on #833). AV1 decodes ran dav1d everywhere (reference_render's software-first): platform AV1 decoders (VT M3+, MF AV1) unexercised; note it in the summary.
- Asked p3b (lane-msg 22528) for the Windows cross set's originals so Linux can decode its av1-web with reference_render.

- orch 22555: row 0 RUN on worker1 OK (3 renders, one at a time, binaries built on t3code; no builds on worker1); asked l2 for the harness (22556). Linux row 2 GPU host: worker2 got an Intel UHD 630 by passthrough (19:31 CET); Vulkan works via `sg render -c` (UHD 630, Mesa 26.0.8). Child on pc-worker 'e child: #823 release build for worker2 iGPU' builds release fin/fin-node/examples at c2f50facc and delivers a tarball to worker2 ~/incoming/823-rel/. Then lane e runs l2's reel harness (asked l2 22658) 3x here under sg render, plus row 0 (l2's 6e22t-audio2h.mjs, #823 comment 22573) 3x. pnpm install done here.

## Next step
0. Finish row 1 (heavy): `pnpm --filter @finisher/fin-node build`, then FIN_REQUIRE_SERVER=1 cargo test -p fin --test all; rerun analyzer.test.ts alone (flake? search issues, file only per the bar); `cargo install wasm-bindgen-cli --version =0.2.129 --locked --root <target>/tools/wasm-bindgen-0.2.129`, then pnpm e2e; post the result on #823.
2. Run the row 6 harness on the Mac under heavy (TMPDIR short, CARGO_TARGET_DIR of lane e); zip the out dir and post it on #823; tell p3b (Windows decodes the Mac H.264 + av1-web files).
3. Decode p3b's Windows cross files (#823 comment 22435, built at 0608dfe04 = d63d8ef60 + a Windows build fix; zip already downloaded, path in the relaunch message; its entries use backslash paths and carry no originals, so ask p3b for a.mp4/b.mp4/tone.wav or regenerate them, and rebind inputs.local.json) and l2's Linux av1-web (location in l2's lane-msg 22363 on #833) on the Mac with reference_render --export; post the table.

## Blockers/questions
- Owed outside this Mac: Linux row 2 on a real-GPU host (Intel iGPU); row 0 on the slowest host; the D31-minimum row (no host); Windows row 2 (bench not idle); row 10 owner uploads and Safari playback; row 4 VFR/edit-listed owner fixtures and the per-frame distribution (oracle reads originals software-only); row 11 CI.

## Last verification
- 2026-12-04 14:21 CET: row 1 first pass (see Status). 13:10 CET: cargo test -p fin-workers --test all self_sandbox_macos:: 11/11, and 11/11 with FIN_TEST_MAC_VM=1, at d63d8ef60.

# sp6e-j — 6E Batch J, Linux tasks (32, 30, 31)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Batch J: Task 32 (template
`video.encoder: "software"`), Task 30 (`media.encoderQuality` per-machine check), Task 31
(chooser + `encoder_allowed` under OD4). Gitea #145, #143, #144.

## Status
- Tasks 32, 30, 31 done on Linux; three review rounds fixed.
- Final review 2026-11-20: host API now 1.6.0 (integration took 1.5.0 for 7G Task 9);
  dual-GPU adapter binding, VideoToolbox software hold, mf-hw held out of qualification until
  Task 33 (fd783e2f0, 4d677f20e; design by Fable, in the plan and spec §6.1).
- Gaps filed: #391, #392, #393; Windows test notes on #146. Audio GPU policy unchanged (OD4).

## Next step
- Land into sp4c-edit-breadth. Then Tasks 33 (Windows, #146), 34 (macOS, #147).

## Blockers/questions
- None.

## Last verification
- 2026-11-21 lavapipe host, after the integration merge and the three fixes: cargo test
  --workspace, clippy -D warnings, gates 50/50, e2e all green; pnpm test 2 load flakes that pass
  alone (#426, #427); e2e render/proxy/look PASS on lavapipe (layers needs FIN_FONT_CACHE);
  media-render* and media-encoder-quality vitest 103/103 on lavapipe. Codex review: no blockers.
- 2026-11-20: Mac run on 5604ca741 (before the fixes): Task 20 rows, vt_hang,
  media_render_platform 3/3 ok; the iPhone fixture row skipped (no FIN_MEDIA_FIXTURES).
- Fixes: vitest media-encoder-quality 15/15; fin-workers bins 39, media_render* green,
  media_encoder_quality 1; fin-codecs registry 16; clippy, fmt, finisherd typecheck clean.
- Mac 2026-11-20 on cca70ed65: clippy clean; apple_encode 14/14 (the hold refuses VT's
  hardware session, typed); Task 20 rows, vt_hang, encoder_quality, render_encode,
  media_render_platform 3/3, media_encoder_quality ok.
- Re-review 3 (2026-11-20): one macOS fixture blocker, fixed (7eba3d398); Mac on 7eba3d398:
  fin-workers bins 37/37, clippy clean; apple_encode 14/14 and platform rows on 3c1e924e4.

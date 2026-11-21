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
- Merge integration; full set with `pnpm e2e render` on lavapipe; land. Then Tasks 33 (Windows, #146), 34 (macOS, #147).

## Blockers/questions
- Full set on worker1 at 216e189f3 (after the 6F/6B-2/6D merge): fix before landing:
  `fin` diag::tests::registry_names_are_in_core_tables (`--requalify` not in CLI_FLAGS);
  fin-wasm fonts golden stale (#409); fin-node render-prepare.test.ts expects no `software`
  in params.json. Everything else green (clippy, gates 50/50, e2e all incl. render).

## Last verification
- 2026-11-20: Mac run on 5604ca741 (before the fixes): Task 20 rows, vt_hang,
  media_render_platform 3/3 ok; the iPhone fixture row skipped (no FIN_MEDIA_FIXTURES).
- Fixes: vitest media-encoder-quality 15/15; fin-workers bins 39, media_render* green,
  media_encoder_quality 1; fin-codecs registry 16; clippy, fmt, finisherd typecheck clean.
- Mac 2026-11-20 on cca70ed65: clippy clean; apple_encode 14/14 (the hold refuses VT's
  hardware session, typed); Task 20 rows, vt_hang, encoder_quality, render_encode,
  media_render_platform 3/3, media_encoder_quality ok.
- Re-review 3 (2026-11-20): one macOS fixture blocker, fixed (7eba3d398); Mac on 7eba3d398:
  fin-workers bins 37/37, clippy clean; apple_encode 14/14 and platform rows on 3c1e924e4.

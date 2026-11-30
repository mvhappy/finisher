# fu-228-mac-av1

Goal: #228 macOS rows: the VideoToolbox AV1 gate confirms a session opens (VM on GitHub macos-15
says hardware AV1 but has no decoder); codex.test.ts on macOS investigated.

Status: AV1 gate fixed and verified on an M4 (true path) and by a forced failure (false path).

Next step: lane b lands it; confirm GitHub macos-15 goes green on the AV1 rows.

Blockers/questions: none.

Last verification: fin-codecs apple_decode/apple_decode_review/probe/apple_av1_gate and the
fin-workers media suites green; clippy -D warnings and fmt clean on fin-codecs.

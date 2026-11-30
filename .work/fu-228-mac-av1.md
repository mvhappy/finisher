# fu-228-mac-av1

Goal: #228 macOS rows: the VideoToolbox AV1 gate confirms a session opens (VM on GitHub macos-15
says hardware AV1 but has no decoder); codex.test.ts on macOS investigated.

Status: AV1 gate review applied: only a definite answer is kept (a "no decoder" status, no
hardware decode, or a session made); any other failure is retried once and answers no that time
only. Tests: apple_av1_gate (false path), apple_av1_gate_kept (what is kept), apple_av1_gate_hw
(off a VM the gate equals VTIsHardwareDecodeSupported). The gate answers true on an M4.

Next step: lane b lands it; confirm GitHub macos-15 goes green on the AV1 rows.

Blockers/questions: codex.test.ts on macOS (8 fail) is not fixed here; lane e took it (#833).
The Codex probe's proof socket <server-data>/agents/host-<ulid>/fin/p.sock is 106 bytes under
the eval's temp run folder (macOS limit 103), listen EINVAL -> INTERNAL.

Last verification: fin-codecs apple_decode, apple_decode_review, probe, apple_av1_gate,
apple_av1_gate_kept, apple_av1_gate_hw green (the first three also with
FIN_REQUIRE_PLATFORM_CODECS=1); fin-workers media_* suites green (280 passed); clippy
-D warnings (all targets with testing, and --lib) and fmt clean on fin-codecs.

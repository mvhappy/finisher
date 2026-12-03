# fu-228-vm-worker

## Goal
#228 judge ruling (B): keep WORKER_IOKIT; self_sandbox_macos asserts the VM's degraded result
(no Metal, no VideoToolbox) strictly; VideoToolbox offered only where a session opens.

## Status
- Done: videotoolbox_available gate (session check only in a VM; real Mac kept yes, no session);
  apple_vt_gate test; four self_sandbox_macos tests with VM branches (Metal archive test too);
  FIN_TEST_MAC_VM and FIN_TEST_SANDBOX_NO_IOKIT hooks; spec 7 §25.4 item and product change.
- Done (Codex review): VM gate check bounded by the proxy hang deadline on a detached thread
  (apple/gate.rs; a stall is a kept no) and first ask serialised; VM assertions in the look,
  capabilities and proxy tests no longer skip on the unconfined controls.
- Done (Codex re-check): gate checks counted before their thread starts (no flake); VT_GATE
  import only under testing; AV1 gate asks the VT gate first and, in a VM, runs bounded by the
  same helper (a hang is a kept no); VM proxy input is SVT-AV1-made; VM Metal test runs the
  confined look whatever the unconfined GPU or recording does, and checks the user's cache.
- Done (Codex re-check 2): one shared gate helper (gate::Kept) serialises the AV1 gate's first
  ask as the VT gate's (retry policy kept), with a concurrency test; AV1 test keeps the VT gate
  at yes; user Metal cache denial asked of a probe file the test puts there (always runs).
- Done (Codex re-check 3): Metal cache probe made exclusively under a random name (tempfile),
  owned before writing, folder removed only if this test made it; gate::Kept unit tests
  (gate_tests.rs: latch + waiter count, transient/definite/poison); AV1 test single-ask.

## Next step
- Lane b reviews and lands; then confirm GitHub macos-15 runs the VM branches green.

## Blockers/questions
- None.

## Last verification
- macOS (Apple M4): fin-codecs --features testing 380/0, also with FIN_TEST_MAC_VM=1;
  Kept unit tests and apple_av1_gate_kept 20/20 each, both modes (Kept concurrency test fails
  3/3 with the lock removed: no asker waits); self_sandbox_macos 11/11 hardware and 11/11 with
  FIN_TEST_MAC_VM=1 FIN_TEST_SANDBOX_NO_IOKIT=1, no probe left in the Metal cache; clippy
  -D warnings (fin-codecs no features and testing, fin-workers test-hooks); fmt,
  check-file-size, check-test-waits clean.
- Not run here: the VM Metal test's unrecorded-archive fallback (a real GPU records it).

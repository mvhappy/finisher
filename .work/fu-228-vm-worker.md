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

## Next step
- Lane b reviews and lands; then confirm GitHub macos-15 runs the VM branches green.

## Blockers/questions
- None.

## Last verification
- macOS (Apple silicon), 34f328954: fin-codecs --features testing 376/0 (apple_vt_gate also under
  FIN_TEST_MAC_VM=1); self_sandbox_macos 11/11 hardware and 11/11 with FIN_TEST_MAC_VM=1
  FIN_TEST_SANDBOX_NO_IOKIT=1; clippy -D warnings (fin-codecs default and testing, fin-workers
  test-hooks); fmt, check-file-size, check-test-waits clean.

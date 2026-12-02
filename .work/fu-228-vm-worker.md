# fu-228-vm-worker

## Goal
#228 judge ruling (B): keep WORKER_IOKIT; self_sandbox_macos asserts the VM's degraded result
(no Metal, no VideoToolbox) strictly; VideoToolbox offered only where a session opens.

## Status
- Done: fin-codecs videotoolbox_available gate (decodes/encodes ask it), apple_vt_gate test;
  three self_sandbox_macos tests renamed with VM branches; FIN_TEST_MAC_VM and
  FIN_TEST_SANDBOX_NO_IOKIT test hooks; spec 7 §25.4 item.

## Next step
- Lane b reviews and lands; then confirm GitHub macos-15 runs the three VM branches green.

## Blockers/questions
- Out of scope, still red on macos-15: a_confined_media_worker_uses_finishers_metal_archive_and_not_the_users_cache (GPU_UNAVAILABLE under the profile).

## Last verification
- macOS (Apple silicon): self_sandbox_macos 11/11 hardware; its 3 VM-path tests 3/3 with
  FIN_TEST_MAC_VM=1 (red without the gate); fin-codecs --features testing all green; fin-sandbox
  test-hooks 178/0; clippy -D warnings (fin-workers, fin-codecs, fin-sandbox, feature variants);
  fmt, check-test-waits, check-file-size, check-encoder-call-sites, check-test-hooks clean.

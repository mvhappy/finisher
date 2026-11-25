# fu-544-export-fail-closed

## Goal
#544: prove at worker level that an export or QA render never encodes on unqualified hardware
(OD4), and make `mf_encode`'s Export tests open Microsoft's MFT so hardware hosts run them.

## Status
- No fail-open found: `mf-hw` is class `gpu`, so `qualified_only_in` drops it unless the plan
  lists it qualified under this machine's envId; the host chooser also skips unqualified hardware.
- Worker test `render_fail_closed_test.rs` (job params/extra -> `export_encoders` -> `open`).
- `export_backends` split: `export_encoders(p, backends, env)` (testable without a GPU).
- `mf_encode.rs` `open` uses `backends_for`: Microsoft's MFT only for non-proxy purposes.

## Next step
- Owner review, then land into sp4c-edit-breadth; run `mf_encode` on a Windows host
  (`FIN_REQUIRE_PLATFORM_CODECS=1`) to confirm the five Export cases run instead of skipping.

## Blockers/questions
- `mf_encode.rs` is cfg(windows); not compiled here (windows-gnu cross-check stops at
  fin-dav1d-sys's C build).

## Last verification
- cargo test fin-workers (bin, media_render, media_render_platform), fin-codecs, fin-media --lib: pass
- fmt --check, clippy -D warnings (fin-workers, fin-codecs, fin-media): clean
- finisherd typecheck: pass; scripts/gates.mjs: 57/57

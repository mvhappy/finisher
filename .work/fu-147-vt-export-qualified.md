# fu-147-vt-export-qualified

Goal: 6E Task 34 (#147): VideoToolbox hardware under the export quality check, and its software path.

Status: done on macOS arm64; awaiting review and merge into sp4c-edit-breadth (not merged).

Next step: review; on merge, close #147 citing the merge commit.

Blockers/questions:
- Owner: a Mac where both a hardware session and a software hold work would need a second, software row for `videotoolbox` (rows keyed by backend+codec). None known; `vt_software_encoder_found_or_recorded` fails there. Decide only if one turns up.

Last verification (2026-11-25, Apple M4, macOS 27, FIN_REQUIRE_PLATFORM_CODECS=1):
- cargo test -p fin-codecs --test apple_encode: 16 passed
- cargo test -p fin-workers --features testing --test media_encoder_quality --test media_render_platform: 6 passed
- cargo test -p fin-workers --features testing --test media_render_t5 macos: 2 passed (t5_h264_vt_hardware_social, h264_level_signalled)
- cargo clippy -p fin-codecs -p fin-workers --all-targets -D warnings: clean

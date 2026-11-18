# sp6b2-c (6B-2 Batch C: Tasks 9 and 10)

Goal: Task 9 (libvpx VP9 decode on Linux), then Task 10 (Linux probe rows and codecPlugin guidance).
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md (revision 4).

Status: Task 9 committed (submodule v1.17.0 6df3ec34, fin-vpx-sys, fin-codecs::vpx, tests/vpx.rs). Task 10 next.
Next step: Task 10: probe/linux.rs backends (dav1d, libvpx, svt-av1), Gap::H26xPluginLinux (codecPlugin), delete LinuxDecodeLater and Batch::B6b2 (journal GuidanceBatch keeps 6B-2), fixtures, proxy-lib.mjs, generated TS.
Blockers/questions: none. aarch64 libvpx config is generated with a host-gcc stand-in; not built or tested here.
Last verification: cargo test -p fin-codecs -p fin-vpx-sys --features testing pass; clippy -D warnings clean; gates 42/42; TSan run: no report in libvpx.

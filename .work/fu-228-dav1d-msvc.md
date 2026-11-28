# fu-228-dav1d-msvc

Goal: #228 (XCUT-1): fixes for the GitHub 3-OS CI reds of run 46073073009.

Status:
- release-binaries path: fixed earlier on integration (25418d58d).
- fin-store claim.rs dead-code warning on Windows: fixed (list_by is unix-only).
- Windows fin-dav1d-sys (MSVC 14.52 refuses dav1d's compat stdatomic.h): MSVC C11 atomics when supported.
- sandbox (windows-2025) escape_windows.rs:914: owned by l4 (l4-189-windows-ready, probe spawn uses pipes).

Next step: on the PC slot, an MSVC build of fin-dav1d-sys; then land and ask orch for the GitHub run.

Blockers/questions:
- Windows slot: waiting for p3b to mail "p3b go".

Last verification: Linux clippy -p fin-store -p fin-dav1d-sys clean; cargo check --target x86_64-pc-windows-gnu -p fin-store and -p fin-sandbox --all-targets clean.

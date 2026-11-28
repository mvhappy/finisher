# fu-228-dav1d-msvc

Goal: #228 (XCUT-1): fixes for the GitHub 3-OS CI reds of run 46073073009.

Status:
- release-binaries path: fixed earlier on integration (25418d58d).
- fin-store claim.rs dead-code warning on Windows: fixed (list_by is unix-only).
- Windows fin-dav1d-sys (MSVC 14.52 refuses dav1d's compat stdatomic.h): MSVC C11 atomics when supported.
- sandbox (windows-2025) escape_windows.rs:914: the probe's spawn opens NUL, which the runner's container is denied; asked p3b.

Next step: one Windows MSVC build of fin-dav1d-sys (PC slot from p3b/l4), then land; ask orch for the GitHub run.

Blockers/questions:
- escape_windows.rs:914 fix: waiting on p3b (owner of the sandbox rows).

Last verification: cargo clippy -p fin-store -p fin-dav1d-sys --all-targets -D warnings (Linux) clean; cargo check -p fin-store --target x86_64-pc-windows-gnu clean.

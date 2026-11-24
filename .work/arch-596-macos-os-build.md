# arch-596-macos-os-build

Goal: #596's macOS item: confirm a confined media worker reads SystemVersion.plist.

Status: confirmed under the real kernel with the production worker policy
(fin-sandbox escape_macos the_worker_shape_reads_the_os_build).

Next step: land; the rest of #596 (tests, frames.ts comment) waits for arch-d40-schema9.

Blockers/questions: none.

Last verification: cargo test -p fin-sandbox --test escape_macos worker_shape (2 passed); clippy clean.

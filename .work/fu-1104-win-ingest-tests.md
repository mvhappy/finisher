# fu-1104-win-ingest-tests

Goal: Gitea #1104: Windows variants of fin-probe's cfg(unix) ingest_place link tests (junction and dir symlink as sources/, ancestor swapped for a junction, swapped sources during place, sweep through a junction, NTFS case-only names); build and pass on Windows.

Status: Windows tests written; Windows clippy and Linux test green; awaiting p3b Windows run.

Next step: clippy for x86_64-pc-windows-gnu, Linux test run, push, ask p3b to run `cargo test -p fin-probe --features test-hooks --test ingest_place` on the Windows PC.

Blockers/questions: none (p3b: Developer Mode is on; PC queued behind lane a #189).

Last verification: clippy --target x86_64-pc-windows-gnu -D warnings clean; Linux ingest_place 33 passed.

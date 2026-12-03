# fu-1104-win-ingest-tests

Goal: Gitea #1104: Windows variants of fin-probe's cfg(unix) ingest_place link tests; build and pass on Windows.

Status: done, ready to land (not submitted). Six windows:: tests in crates/fin-probe/tests/ingest_place.rs; merged origin/sp4c-edit-breadth.

Next step: L3 lands the branch; close #1104 citing the merge commit.

Blockers/questions: none.

Last verification: @31b5d4576: p3b Windows 11 windows:: 6/6 (swap Ok confirmed); Windows-target clippy -D warnings clean; Linux ingest_place 33/33; pnpm gates PASS on pc-worker.

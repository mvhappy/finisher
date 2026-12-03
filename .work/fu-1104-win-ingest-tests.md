# fu-1104-win-ingest-tests

Goal: Gitea #1104: Windows variants of fin-probe's cfg(unix) ingest_place link tests (junction and dir symlink as sources/, ancestor swapped for a junction, swapped sources during place, sweep through a junction, NTFS case-only names); build and pass on Windows.

Status: all 6 Windows tests green on p3b @8cc21bb69; swap test now asserts both outcomes; merged origin/sp4c-edit-breadth.

Next step: p3b reruns the two swap tests (--nocapture, swap lines); then pnpm gates on pc-worker; rm ~/.cache/fin-targets/l3-1104.

Blockers/questions: none (p3b: Developer Mode is on; PC queued behind lane a #189).

Last verification: clippy --target x86_64-pc-windows-gnu -D warnings clean; Linux ingest_place 33 passed.

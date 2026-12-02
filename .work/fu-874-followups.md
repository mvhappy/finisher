# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status: (1) and (2) done; lane B's #831 review defect fixed (a standalone Codex in the denied `~/.codex` is granted as one file, `binaryDenied` elsewhere) and the Codex security review's four blockers of f8258d210 fixed (hole only for the launched `program`, nlink 1 on Linux and macOS for that file alone (`oneLink`; other file roots may be hard-linked), macOS file-type check, deny paths in both forms, npm-layout `binaryDenied`), and the re-check's deny-origin blocker of 66cb5560f (a lift or the program hole crosses a path only when every entry reaching it is the CLI's own home; dangling links denied at their target), and re-check 3's of abf8f38f6 (deny sources are kinds, `DenySource`; an unresolvable deny refuses the policy); the blockers of the reviews of f8ae69812, ec8451e37, 61e61238c and 8f5231eb5 fixed (held-folder schema reader, reachability classifier with duplicate-key groups, schema-position normalisation, identity with ctime checked before exec, one-descriptor native macOS ACL read, allowlist classifier, one-link bundle on Windows, unreadable identity refused); the Codex detect deadline tests fire a held timer instead of timing the sandbox's open; the guard's deny-list throw tested to fail the start; detect test waits on conditions (check-test-waits); merged with sp4c-edit-breadth (4c50fe0e6).

Next step: lane c: land-check on a Linux host (lavapipe); not submitted to the land queue.

Blockers/questions: land-check is not run on this Mac (no software GPU adapter: FIN_GPU=software fails the media tests here).

Last verification (after the merge 4c50fe0e6, Mac only): fin-sandbox 36/36 test binaries green; check-test-waits clean; vitest sandbox/Codex/guard/seams/detect/scope-marker/exports-pin files green (the detect files' 60 s timeouts at load 33-43 pass alone at normal load); finisherd typecheck clean; pnpm gates 66/66.

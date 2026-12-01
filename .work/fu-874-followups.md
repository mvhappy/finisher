# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status: (1) and (2) done; lane B's #831 review defect fixed (a standalone Codex in the denied `~/.codex` is granted as one file, `binaryDenied` elsewhere) and the Codex security review's four blockers of f8258d210 fixed (hole only for the launched `program`, nlink 1 on Linux and macOS for that file alone (`oneLink`; other file roots may be hard-linked), macOS file-type check, deny paths in both forms, npm-layout `binaryDenied`); the blockers of the reviews of f8ae69812, ec8451e37, 61e61238c and 8f5231eb5 fixed (held-folder schema reader, reachability classifier with duplicate-key groups, schema-position normalisation, identity with ctime checked before exec, one-descriptor native macOS ACL read, allowlist classifier, one-link bundle on Windows, unreadable identity refused); the Codex detect deadline tests fire a held timer instead of timing the sandbox's open; merged with sp4c-edit-breadth.

Next step: lane c: land-check on a Linux host (lavapipe); not submitted to the land queue.

Blockers/questions: land-check is not run on this Mac (no software GPU adapter: FIN_GPU=software fails the media tests here).

Last verification (security-review fixes): fin-sandbox all suites and clippy clean on macOS; on Linux lib 84, escape_agent_linux 14, profiles 20, launcher 5, namespace 10, landlock 12, the rest green (spawner_linux needs the real node on PATH, not a mise shim); targeted vitest 63 files 2063 passed (short TMPDIR, CLAUDE_CONFIG_DIR unset, 60 s timeouts); typecheck clean; gates 62/62.

# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status: (1) and (2) done; lane B's #831 review defect fixed (a standalone Codex in the denied `~/.codex` is granted as one file, `binaryDenied` elsewhere); the blockers of the reviews of f8ae69812, ec8451e37, 61e61238c and 8f5231eb5 fixed (held-folder schema reader, reachability classifier with duplicate-key groups, schema-position normalisation, identity with ctime checked before exec, one-descriptor native macOS ACL read, allowlist classifier, one-link bundle on Windows, unreadable identity refused); the Codex detect deadline tests fire a held timer instead of timing the sandbox's open; merged with sp4c-edit-breadth.

Next step: lane c: land-check on a Linux host (lavapipe); not submitted to the land queue. The new Linux escape test `a_cli_installed_in_its_denied_home_runs_as_one_file` needs a Linux run.

Blockers/questions: land-check is not run on this Mac (no software GPU adapter: FIN_GPU=software fails the media tests here).

Last verification: fin-sandbox all suites (lib 74, escape_macos 23) and clippy clean; targeted vitest 26 files 396 passed (TMPDIR short, CLAUDE_CONFIG_DIR unset, 60 s timeouts at load ~90); typecheck clean.

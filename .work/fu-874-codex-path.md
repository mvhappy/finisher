# fu-874-codex-path

Goal: #874 owner decisions A (the user's codex, pin as drift reference) and B (CLI homes from the
login shell + agents.<cli>.home), plus the Codex-review blockers on 014e68664 (trust check, launch
the probed realpath, Windows .com/.exe, sign-in lines from the server, fresh re-reads the login PATH).

Status: built, merged with origin/sp4c-edit-breadth (b95f58a20), gates 61/61 at 47f66a51c.

Next step: lane c reviews (Codex review), then the land queue; close #874 after the merge.

Blockers/questions:
- Owner: packaging still fetches the pinned codex (scripts/codex-pin.mjs); unused at runtime. Remove?
- Owner: macOS Intel Homebrew's /usr/local/bin is group admin-writable: the trust check skips it.

Last verification: targeted vitest 167/169 (2 cold-start 5 s timeouts, pass alone), finisherd tsc 0,
node scripts/gates.mjs 61/61; real codex found via the mise shim and mapped to its native binary.

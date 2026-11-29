# p3-861-win-ts

## Goal
#861 TS half: the 28 finisherd/eval/preview vitest files and eval's managed-settings EPERM that fail only on Windows 11. (fin-store and fin-wasm are lane l4's, on its own branch.)

## Status
- 25 of the 29 files (28 + the new managed-settings test) pass on Windows 11 and Linux.
- Product fixes: eval armNoChildren waits out a held managed-settings.json; font cache and capability-URL files never read through a link on Windows (media/no-follow.ts).
- Several "failures" in #823's run were the bench's TEMP inheriting Authenticated Users (SERVER_DATA_UNSAFE, refused correctly); TEMP in the user profile clears credentials, library/stages, eval guard-run.

## Next step
- agent-codex-probe real_binary_passes_predicate: the Windows Codex ignores HOME/USERPROFILE (Windows profile API), so the probe's throwaway home is the user's real ~/.codex; the isolation check refuses it. Needs an owner decision (probe CODEX_HOME on Windows vs plan 7D Task 19 "no CODEX_HOME").
- Codex secret_auth_storage is default-on in the Windows build, unclassified in FEATURE_POLICY; `pnpm codex:pin` on Windows rewrites the committed (Linux) features.txt. Owner to classify.
- projects "a project folder removed while it opens": lease released on Windows where the test expects not; fin-store lease behaviour, sent to l4.
- plugins-sdk-e2e: over SSH the plugin sandbox's private desktop is denied; run it in the desktop session (p3-fin-suites task) to see whether anything is left.
- preview lottie-slots: skipped without a Windows wasm build; build it (node scripts/build-wasm.mjs) and run; likely l4's lottie golden.

## Blockers/questions
- The two Codex items above are owner decisions.

## Last verification
- Windows 11 (SSH session, 547eaf124): media-no-follow, media-http, font-url, managed-settings, media-original-fs-callers, media-refresh, agent-claude-account: 106 passed, 1 skipped (media-http link swap, as before); managed-settings 3/3 more runs; one rename over a held file fails EPERM without the retry. Earlier (0df85a484): 23 of the 29 files passed; media-refresh and media-vetted then passed. Left: codex probe, projects lease, plugins-sdk-e2e (above).
- Linux (worker1, 547eaf124): the same 7 files, 107 passed; `node scripts/gates.mjs`: all 59 passed.
- After merging integration (l4's half landed; projects.test.ts resolved per l4): the 11 changed
  test files 217 pass on Linux; typecheck clean.

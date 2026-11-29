# fu-810-glass-electron

Goal: #810 glass rows on the macOS host in both Electron shells; record the evening runs.

Status:
- Chromium 8.65 ms and Electron 10.32 ms recorded in spec 6 §29/§30.5/§30.6/§30.7.
- Electron launch hang fixed (window waits on about:blank, the fixture navigates it).
- FIN_GLASS_OUT is a parent folder; each run gets <time>-<shell> under it.

Next step:
- Owner: the open-codecs glass run
  (pnpm --filter @finisher/preview glass -- --shell electron-open-codecs).

Blockers/questions:
- None in the branch.

Last verification: tsc (finisherd, preview both); vitest packages/preview 37 files 464 tests;
gates.mjs 61 passed; land-check every step ok (the known bash 3.2 exit after its summary).

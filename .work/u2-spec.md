# u2-spec

## Goal
Rewrite spec 4 §4.9 (multi-device record format, D1) from proposed to decided per the owner's
U2-a (b), U2-b (c), U2-c (a), U2-d (a) of 2026-11-18, with the stage plan and an Owner check list;
make the pointers (spec 4 §2 p4, §3.3, §3.5, §3.13, §4.1, §4.6; arch §6.5, §6.7; mobile note §2)
consistent. Docs only.

## Status
- §4.9 rewritten as decided (4.9.1–4.9.7) with stage plan and Owner check; pointers updated
  (spec 4 §2 p4, §3.3, §3.5, §3.6.2 6a, §3.13, §4.1, §4.6 item 7; arch §6.5, §6.7; mobile note §2).
- TASKS.md (SYNC-1, CORE-4) not touched: stage branches update it.

## Next step
- Owner reviews §4.9 on `u2-spec` before Stage 1 starts. Do not merge into integration first.

## Blockers/questions
- Owner check list at the end of §4.9.

## Last verification
- 2026-11-18: `node scripts/gates.mjs` all 40 passed (full run, cargo-deny included).

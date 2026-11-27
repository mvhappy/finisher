# sp8c-f23a-refset (8C Task 23a, #815, lane l2)

## Goal
Reference set before any label: PROTOCOL.md, LABELLING.md, clips.json (seeded draw), speech-labels.mjs, the labelling tool; then one owner issue.

## Status
- Done: protocol, guide, rules, tool, tests; en/de/es/fr drawn (draw reproduces byte for byte); MLS pt/es/fr/de pinned by first fetch (MD5 matched).
- Done: Fable judge rulings and Opus review findings (9) all fixed; plan ticks 23a with an As-built note.
- Owner issue #847 already opened (before the stop order); it names sp4c-edit-breadth, so land 23a before the owner starts.
- Clip cache (all four drawn languages + MLS archives, ~66 GB) on this host at ~/models-cache/speech-fixtures.
- uk, pt: owed until the owner imports Common Voice 27.0 (LABELLING.md).

## Next step
- `pnpm regen` (no diff) and `node scripts/gates.mjs` under the heavy lock (both not yet run to completion: lock queue).
- Land: merge integration, `merge: sp8c-f23a-refset (8C Task 23a, #684) into sp4c-edit-breadth` (Task: #815), comment SHA on #815/#684/#847; wt-done; rm target dir ~/.cache/tgt-l2-8c23.

## Blockers/questions
- none

## Last verification
- 2026-11-27: node --test speech-labels, speech-label, speech-label/corpora, speech-fixtures, archive: 40 pass.
- Live tool: 403 without/wrong token, foreign Host, foreign Origin; loopback socket only; bad save 400 with reasons; unknown clip 404; headless Chromium round trip (mark, skip, nudge, undo, save) on fr, no console errors.

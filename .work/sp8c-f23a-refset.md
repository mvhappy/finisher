# sp8c-f23a-refset (8C Task 23a, #815, lane l2)

## Goal
Reference set before any label: PROTOCOL.md, LABELLING.md, clips.json (seeded draw), speech-labels.mjs, the labelling tool; then one owner issue.

## Status
- Protocol, guide, rules, tool and tests in; en, es, fr drawn; MLS pt/es/fr pinned by first fetch (MD5 matched).
- de: MLS german opus (31 GB) downloading via `speech-fixtures.mjs pin`; then `speech-labels.mjs draw --lang de`.
- uk, pt: owed until the owner imports Common Voice 27.0 (account; LABELLING.md).

## Next step
- Draw de; As-built note + tick 23a in the plan; gates; Opus review; owner issue; land.

## Blockers/questions
- none

## Last verification
- node --test speech-labels, speech-label, corpora, speech-fixtures, archive: 37 pass.

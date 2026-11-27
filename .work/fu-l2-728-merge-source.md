# fu-l2-728-merge-source

Goal: #728 merge_source dropped (owner 2026-11-27): merged captions have no source, resync skips them; model step 12 -> 13 (breaking).
Status: implemented and committed (A semantics, B bump, skew re-pin); checks and one Opus review running.
Next step: fix review findings; fresh fetch (integration still at schema 12, else renumber); land into sp4c-edit-breadth; comment and close #728.
Blockers/questions: none.
Last verification: fin-core, fin-store, fin-wasm/plugin-sdk/plugin-api/fin-node, fin selected tests green before the last integration merge; rerun pending.

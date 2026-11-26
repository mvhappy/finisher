# sp8c-d15-cold — 8C Task 15: the cold plugin kind and `analyze` v1 (Gitea #684)

## Goal
Plan `docs/superpowers/plans/2026-11-15-sub-project-8c-analysis-speech.md` Task 15: `plugins/host/wiring.ts`
extracted from `main.ts` (no behaviour change), `coldPluginKind` (`plugins/host/cold.ts`), the `analyze` v1 kind
(`jobs/kinds/analyze.ts`), `analyze@1` in fin-node `jobhost/params.rs`, context handles/grants for cold kinds.

## Status
- Wiring extraction done (own commit).

## Next step
- Tests first (`plugins-cold.test.ts`, `analysis-kind.test.ts`), then implement.

## Blockers/questions
- Gitea unreachable (home DNS): push/land wait for it.

## Last verification
- `tsc -p apps/finisherd` clean after the extraction.

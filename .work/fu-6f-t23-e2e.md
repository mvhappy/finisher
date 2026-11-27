# fu-6f-t23-e2e: 6F Task 23, the e2e `preview` scenario and its CI job

## Goal
`scripts/e2e/{preview.mjs, preview-lib.mjs, preview-lib.test.mjs}` plus `.github/workflows/preview.yml`. Plan: 6F Task 23 (see its "As built" note).

## Status
Scenario passes locally (`node scripts/e2e.mjs --skip-build preview`, 36 s); lib tests 16/16; workflow written and YAML-parsed, no actionlint here.

## Next step
Final `pnpm e2e -- preview`, `pnpm test:gates`, `node scripts/gates.mjs`; report.

## Blockers/questions
`scripts/build-wasm.test.mjs` `main_build_instantiates` fails when `dist/wasm` is built (the wasm now exports `schemaVersion`, #720); not this branch's.

## Last verification
preview-lib tests 16/16; e2e preview PASS; test:gates 982/983 (the one above).

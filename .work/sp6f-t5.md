# sp6f-t5: pinned fonts for the browser (6F Task 5)

## Goal
`fonts.url` serves pinned font files (cache and font assets) through capability URLs.

## Status
- Fix round 2 committed locally, not pushed: open/stat of a font asset's file timed with the copy,
  read loop stops once the deadline has answered, header says when the sweep runs.

## Next step
- Build fin-node (`build`, `build:test`) on a host with free memory; watch the three new tests in
  `apps/finisherd/test/font-url.test.ts` fail on the pre-fix `font-stage.ts`, then pass.
- Typecheck finisherd; vitest `font-url.test.ts` and `font-url-chain.test.ts`; file-size and
  commit-message checks (base `home/sp4c-edit-breadth`); then push to `sp6f-t5`.

## Blockers/questions
- Build host out of memory (swap full): fin-node build and tsc could not finish there.

## Last verification
- None for fix round 2 (no check completed).

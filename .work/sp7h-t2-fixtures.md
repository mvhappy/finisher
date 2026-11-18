# sp7h-t2-fixtures (plan 7H Task 2)

## Goal
Fixture manifest, cache and licence gate; the Spring excerpt pinned for `reframe-9x16`.

## Status
- Done: `scripts/check-eval-fixtures.mjs` (in `pnpm gates`), `scripts/fixture-cache.mjs` (fetch, derive: segment/concat/amiWords on WAV and AMI XML, path), `packages/eval/src/fixtures.ts`, tests.
- `evals/fixtures.json` has no items yet: the Spring film is not publicly downloadable (every Spring video asset on Blender Studio says "Login to Download"; download.blender.org has no Spring folder).

## Next step
- Owner decides the reframe source: a Blender Studio sign-in to fetch Spring (manual drop into the cache, hash-pinned), or another admitted film with a public rendition (Tears of Steel 720p, CC BY 3.0, download.blender.org).
- Owner decides the video cut tool: system ffmpeg stream copy (dev-only, version-pinned) or a repo-native remux; then add a `segment` method beside `wav`.
- Pin source and excerpt, fetch + derive twice, tick Task 2 in TASKS.md.

## Blockers/questions
- The two decisions above.

## Last verification
- `pnpm test:gates` pass; vitest `packages/eval/src` pass; `tsc -p packages/eval` clean.

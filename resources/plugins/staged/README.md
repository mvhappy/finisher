# Staged package files

Files of a bundled plugin whose manifest has not landed yet. `resources/plugins/bundled/` may
hold only complete packages: `fin-node`'s build hashes every folder there and needs its
`finisher-plugin.json` (8A plan Task 10). The task that adds a package's manifest moves its
staged files into `resources/plugins/bundled/<name>/` with `git mv`.

- `speech/`: `@finisher/speech`'s model lock and data cards (sub-project 8C Task 1). Task 21
  moves them into `resources/plugins/bundled/speech/` beside the manifest.
  `scripts/check-model-pins.mjs` and `scripts/check-model-age.mjs` read both places.

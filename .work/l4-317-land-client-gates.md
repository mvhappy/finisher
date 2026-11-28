# l4-317-land-client-gates

Goal: the merge queue (scripts/land-check.sh) runs the client gates as preview.yml's client-gates job (#317).

## Status
- Done: selector, tools setup (exit 2), build and run steps (alone, no rerun), review fixes, online old-tree install.
- Real run (6 busy cores, with fu-317-frame-gates merged locally): passed in 68m10s; client-gates build 29m44s
  (skew-next incremental), client gates 6m06s, 36/36 passed in chromium, electron, electron-open-codecs.
- Submitted to the queue (land submit --lane l4 --remote home, no --task: #317 stays open).

## Next step
- Land after fu-317-frame-gates (it adds skew-edits.json key 15; without it the skew rows are red on integration).

## Blockers/questions
- none

## Last verification
- node --test scripts/land-*.test.mjs scripts/build-skew-client.test.mjs: 132 pass; pnpm gates 59/59 (c8723a2ce).

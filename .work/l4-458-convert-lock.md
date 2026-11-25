# l4-458-convert-lock

## Goal
#458: lift fsspec >= 2026.6.0, hydra-core >= 1.3.6, lightning >= 2.6.6 in scripts/models/convert/requirements.lock.

## Status
- Done, awaiting coordinator review: overrides.txt (hydra-core, lightning), fsspec floor, telemetry integration excluded,
  convert.py stand_in_for_nemo(), README "Security overrides".

## Next step
- Coordinator review and landing into sp4c-edit-breadth.

## Blockers/questions
- none

## Last verification
- convert_test.py: 22 tests OK; check-pypi-age: 141 packages OK.
- Parakeet + wav2vec2 exports: same set digests under old and new lock.

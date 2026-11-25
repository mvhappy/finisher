# l4-458-convert-lock

## Goal
#458: lift fsspec >= 2026.6.0, hydra-core >= 1.3.6, lightning >= 2.6.6 in scripts/models/convert/requirements.lock.

## Status
- No nemo_toolkit newer than 3.0.0 (caps hydra-core<=1.3.2, lightning<=2.4.0): overrides.txt lifts both; fsspec floor in requirements.in.
- Lock: fsspec 2026.7.0, hydra-core 1.3.8, lightning 2.6.6, packaging 26.3; nv-one-logger-pytorch-lightning-integration excluded.
- convert.py stand_in_for_nemo(): OneLogger TimeEventCallback + NeptuneLogger, the two NeMo load-time imports lightning 2.6.6 breaks.

## Next step
- Real Parakeet export with the new lock; compare set digest with models.lock.json.
- README: compile command, "Security overrides" section, licence table rows, PYSEC-2026-3972 note.

## Blockers/questions
- none

## Last verification
- convert_test.py: 22 tests OK (incl. NeMo import with stand-ins).

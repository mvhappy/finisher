# md1-238-size-classes

## Goal
#238: a look drawing a template above 256 px needs a kept pass at that size class
(1024/2048/4096/8192, `media.templateSizeCheck` v1); the first look triggers it.

## Status
- Up to date with sp4c-edit-breadth; adapted to the looks' wait/backstop (#569) and input names (#327).
- Measured (spec §28.4 costs table); pre-warm planned in spec §11.1; export wiring in 6E Task 19.

## Next step
- Review, then land into sp4c-edit-breadth (owner); close #238 citing the merge.

## Blockers/questions
- None.

## Last verification
- cargo (fin-workers test-hooks): media_template_size_check 6, media_lottie 12, media_look 32,
  media_template_check 13, lotties unit 7; fin-media template_check 6; clippy -D warnings clean.
- vitest: template-size-check, media-look-size-skips, media-look, template-check*,
  template-gate-server, media-templates, media-look-kind: pass. tsc finisherd: clean.

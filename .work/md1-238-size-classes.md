# md1-238-size-classes

## Goal
#238: a look drawing a template above 256 px needs a kept pass at that size class
(1024/2048/4096/8192, `media.templateSizeCheck` v1); the first look checks it and waits.

## Status
- Review of 50b9620cf addressed (B1–B3, O1–O5); merged with sp4c-edit-breadth at 8794f0c16.

## Next step
- Linux run of `address_space_is_by_class` (coordinator), then land; close #238 citing the merge.

## Blockers/questions
- `pnpm e2e layers` on the base fails at step 2: `fin project create` gets ENGINE_BUSY from
  #363's `sweepMattes` at open (passes with the sweep held off locally).

## Last verification
- cargo (fin-workers test-hooks): media_template_size_check 6, media_lottie 13, media_look 32,
  media_template_check 13, media_svgs 6, bin 195; fin-media template_check 6; fin-node
  media_cache 31; clippy -D warnings clean.
- vitest: 17 files (template/size/wait/look/preview/svg/backstop/calls/verdict-store) 252 pass.
- tsc finisherd clean; pnpm gates pass; e2e layers PASS with the matte sweep held off.

# md1-238-size-classes

## Goal
#238: a look drawing a template above 256 px needs a kept pass at that size class
(1024/2048/4096/8192, `media.templateSizeCheck` v1); the first look checks it and waits.

## Status
- Reviews of 50b9620cf, a78377c52 and the ceda9d931 re-check (N1, N2) addressed; merged with sp4c-edit-breadth at 5088c04ce.

## Next step
- Linux run of `address_space_is_by_class` (coordinator), then land; close #238 citing the merge.

## Blockers/questions
- #363's `sweepMattes` at open makes `fin project create` ENGINE_BUSY (e2e layers step 2,
  `template-gate-server` vitest): coordinator's; both pass with the sweep held off locally.

## Last verification
- cargo (fin-workers test-hooks): media_template_size_check 6, media_lottie 13, media_look 32,
  media_template_check 13, media_svgs 6, bin 195; fin-media template_check 6; fin-node
  media_cache 31; clippy -D warnings clean.
- vitest 17 files 257 pass (template-gate-server fails only on #363's ENGINE_BUSY).
- tsc clean; pnpm gates pass; e2e layers PASS with the matte sweep held off locally.

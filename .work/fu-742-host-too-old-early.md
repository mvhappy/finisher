# fu-742-host-too-old-early

## Goal
#742 owner ruling: a feature this host lacks answers PLUGIN_HOST_API before the manifest is parsed
(signed: at fetch, before the download; dev/folder: lenient pre-read), and a gate holds the manifest freeze.

## Status
- (a) fetch checks signed hostApi/requires via TargetCustom::incompatible: done.
- (b)/(c) validate pre-read on a failed strict parse: done.
- (d) manifest_freeze.rs over tests/fixtures/manifest-fields.txt, in pnpm gates: done.
- Spec: sp8 §5.3, §6.1; first-class §3.14 changelog: done.

## Next step
Review and merge into sp4c-edit-breadth; close #742 citing the merge.

## Blockers/questions
None.

## Last verification
2026-11-25: cargo test -p fin-registry -p fin-plugin-api -p fin-errors ok; cargo check -p fin-node ok;
vitest plugins-registries + plugins-lifecycle 51/51; finisherd tsc ok; pnpm gates 57/57.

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
See the branch's final commit message.

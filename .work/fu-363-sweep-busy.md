# fu-363-sweep-busy

Goal: calls right after a project open never fail with ENGINE_BUSY because of the #363 matte sweep.
Status: fix in place (fin-node `sweepMattes` runs in place, not as a long call); test added.
Next step: owner review and land into sp4c-edit-breadth.
Blockers/questions: none.
Last verification: matte-sweep + plugins-hooks + hooks-review 56/56; full finisherd 7113 pass, 1 unrelated flake (library diff.property coverage); cargo test fin-node, clippy -D warnings, typecheck, gates 57/57.

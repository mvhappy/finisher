# fu-363-sweep-busy

Goal: calls right after a project open never fail with ENGINE_BUSY because of the #363 matte sweep.
Status: fix in place (fin-node `sweepMattes` runs in place, not as a long call); test added.
Next step: owner review and land into sp4c-edit-breadth.
Blockers/questions: none.
Last verification: see the branch's commit message.

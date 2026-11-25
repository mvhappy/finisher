# fu-363-sweep-busy

Goal: calls right after a project open never fail with ENGINE_BUSY because of the #363 matte sweep, and no libuv thread parks for it.
Status: sweepMattes is a long call again; the registry runs a call it refused again once it settles (`pastExclusive`); review blocker fixed.
Next step: re-review and land into sp4c-edit-breadth.
Blockers/questions: none.
Last verification: see the latest fix commit (re-review 2: pushRoots through pastExclusive).

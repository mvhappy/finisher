# fu-363-sweep-busy

Goal: calls right after a project open never fail with ENGINE_BUSY because of the #363 matte sweep, and no libuv thread parks for it.
Status: sweepMattes is a long call again; the registry runs a call it refused again once it settles (`pastExclusive`); review blocker fixed.
Next step: re-review and land into sp4c-edit-breadth.
Blockers/questions: none.
Last verification: sweep + plugins-hooks + hooks-review 57/57; full finisherd 7158 pass, 0 fail; cargo test fin-node 327 / test-hooks 352; clippy -D warnings both; typecheck; gates 57/57.

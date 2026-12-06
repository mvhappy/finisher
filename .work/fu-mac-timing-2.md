# fu-mac-timing-2

Goal: the two macOS CI failures of run 47594271465 (agent-claude-detect garbled_version_is_protocol; walk_timeouts first_stat_45s_of_60_is_online).
Status: fixed in tests; submitted to lane b, not landed.
Next step: land; GitHub macOS CI confirms the detect suites' time drop.
Blockers/questions: none.
Last verification: Linux, detect suite 46/46, five sibling suites 151/151, walk_timeouts 40 loaded runs ok, tsc, gates --fast.

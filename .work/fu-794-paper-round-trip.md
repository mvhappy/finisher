# fu-794-paper-round-trip

Goal: #794 — fin's round trip and cli_apply_paper tests match #724's paper edit.
Status: tests fixed (round trip plans transcript.cut on the base less tr1; apply binds $cut1_0).
Next step: review and merge into sp4c-edit-breadth; close #794 citing the merge.
Blockers/questions: none.
Last verification: round_trip 5 ok, cli_apply_paper (FIN_REQUIRE_SERVER=1) 9 ok, clippy -p fin, gates 57 passed.

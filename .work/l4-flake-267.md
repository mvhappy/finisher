# l4-flake-267

Goal: #267, host_common result_then_immediate_exit_is_success flaky under load.
Status: done, review round 1 applied (unserved pipes close after the kill; the reader records a protocol error). Ready for merge into sp4c-edit-breadth.
Next step: merge, close #267 citing the merge commit.
Blockers/questions: none.
Last verification: host_common 8/8 full runs and 40/40 a_missing+protocol_errors runs at load ~24; fin-jobhost tests 29/29 (with and without test-hooks); clippy -D warnings on fin-jobhost (both feature sets) and fin-workers --test host_common.

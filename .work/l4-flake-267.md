# l4-flake-267

Goal: #267, host_common result_then_immediate_exit_is_success flaky under load.
Status: done; two fixes in fin-jobhost (a reader thread that did not start; the protocol-error kill race). Ready for review and merge into sp4c-edit-breadth.
Next step: review, merge, close #267 citing the merge commit.
Blockers/questions: none.
Last verification: host_common 15/15 full runs and 40/40 targeted runs at load ~29; fin-jobhost tests 28/28; clippy -D warnings on fin-jobhost (both feature sets) and fin-workers --test host_common.

# arch-381-close-groups
Goal: #381, fin-workers result_then_immediate_exit_is_success EAGAIN under load.
Status: cause found (1000 groups never closed: a zombie leader and a waiter thread each, against the shared per-user RLIMIT_NPROC); fixed in the test (close after GroupEmpty) with a per-batch reaped-pid guard.
Next step: full set, Codex review, land; then the stream's final report.
Blockers/questions: none.
Last verification: guard fails without close_group; host_common 29/29 under prlimit nproc +400 (failed at +1200 before); clippy, fmt clean.

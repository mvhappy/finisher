# fu-228-win-d

Goal: Windows CI reds from #870's run that fu-228-win-c does not cover (#228).
Status: merged sp4c (lease_store_branch taken from integration's #988 fix, which supersedes ours); left: write_catching_up stepped, cli_render exports afresh on Windows, host_common close_group on a clocked host.
Next step: after the pc-worker quiet window (01:00 CET): build and run the three tests, then land submit.
Blockers/questions: pipe_server max_connections_caps_instances (Connected event timeout) needs a Windows run to diagnose.
Last verification: before the merge, pc-worker: fin-store 3x, host_common 3x + suite, clippy green.

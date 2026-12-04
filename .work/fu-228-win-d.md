# fu-228-win-d

Goal: Windows CI reds from #870's run that fu-228-win-c does not cover (#228).
Status: merged sp4c (lease_store_branch taken from integration's #988 fix, which supersedes ours); left: write_catching_up stepped, cli_render exports afresh on Windows, host_common close_group on a clocked host.
Next step: land (queued).
Blockers/questions: pipe_server max_connections_caps_instances (Connected event timeout) needs a Windows run to diagnose.
Last verification: pc-worker after the sp4c merge: write_catching_up 15/15, close_group 3x, host_common 37/37, cli_render 20/20, clippy -D warnings, fmt.

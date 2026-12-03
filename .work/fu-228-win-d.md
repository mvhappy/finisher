# fu-228-win-d

Goal: Windows CI reds from #870's run that fu-228-win-c does not cover (#228).
Status: lease_store_branch x2, write_catching_up -> advance_stepped; cli_render exports afresh on Windows; host_common close_group on a clocked host.
Next step: local verify (fin-store, fin, fin-workers); land after fu-228-win-c lands.
Blockers/questions: pipe_server max_connections_caps_instances (Connected event timeout) needs a Windows run to diagnose.
Last verification: pending.

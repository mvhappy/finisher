# fu-219-win-rows

Goal: the Windows rows of #219 (R10 bar and call count, ripgrep on a junction, ReFS, subst, identity must-deny probes).

Status: PC runs done at the integration head; fixture asserts the call count on every OS (hang guard gone).

Next step: land (review fixed: owed SMB-mapped letter, hang wording, R10 row).

Blockers/questions: ReFS volume and an SMB-mapped drive letter on the PC (owner).

Last verification: Linux codexo-5 config 26 passed; the PC suites at 24b0e79cb and the branch test all pass.

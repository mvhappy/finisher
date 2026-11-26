# fu-219-win-rows

Goal: the Windows rows of #219 (R10 bar and call count, ripgrep on a junction, ReFS, subst, identity must-deny probes).

Status: PC runs done at the integration head; fixture asserts the call count on every OS (hang guard gone).

Next step: spec 7 §8.6.7 R10 and owed-probes text from the PC results; review; land.

Blockers/questions: ReFS row needs a ReFS volume on the PC (owner, admin).

Last verification: worker1 codexo-5 config 26 passed; PC suites at 24b0e79cb all pass.

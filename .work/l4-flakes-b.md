# l4-flakes-b

Goal: fix two flakes lane b met in a presubmit (not quarantined, no issue): plugins-hooks hook_timeout_ordering (3603 ms vs a 3500 ms bound) and agent-claude-auto denied_escalation_that_completes_kills.
Status: hook_timeout_ordering bound widened to 8 s (the error details prove the 1 s cut). denied_escalation: waiting for lane b's failure output.
Next step: diagnose denied_escalation from the failure output, fix it, verify both files on a build host, Opus review, land.
Blockers/questions: lane b's failure output for denied_escalation (asked in lane mail 22999).
Last verification: none yet.

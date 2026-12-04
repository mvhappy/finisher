# l4-flakes-b

Goal: fix two flakes lane b met in a presubmit (not quarantined, no issue): plugins-hooks hook_timeout_ordering (3603 ms vs a 3500 ms bound) and agent-claude-auto denied_escalation_that_completes_kills.
Status: hook_timeout_ordering bound widened to 8 s (the error details prove the 1 s cut). denied_escalation: the session start failed in the CLI trust walk (getfacl/ls on /tmp failed under load, read as an unreadable ACL); sandbox/acl.ts retries a stalled or unstartable run once at the same 5 s (a spawn failure after 200 ms); a getfacl that exists but failed refuses without ls. Opus re-review: no blockers.
Next step: verify plugins-hooks, agent-cli-trust, agent-claude-auto and typecheck on a build host, Opus review, land.
Blockers/questions: none.
Last verification: Opus review r1 (should-fix applied in the review commit); build-host verify pending.

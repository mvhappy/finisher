# p3-443-refusal

## Goal
#443: a plugin profile that fails to apply in the child (Linux) or whose Windows grant table is
refused reports SANDBOX_UNAVAILABLE and plugin.exit {reason: sandbox}.

## Status
- Linux step tag (fin-jobhost), fin-node aclGrants spelling, finisherd tests, spec 8 §16.1.

## Next step
- Windows: fin-node build + acl-grants/sandbox-refusal tests; Codex review; land; close #443.

## Blockers/questions
- none

## Last verification
- Linux: host_sandbox 5 ok (fails without the fix), fin-jobhost 27 ok, clippy/fmt clean,
  acl-grants + sandbox-refusal 15 ok.

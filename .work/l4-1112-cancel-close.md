# l4-1112-cancel-close

Goal: #1112. A queued job's cancel/fail ends it outside any run, so engine close did not wait and the store closed under the end's tail and the cancel's view read (unhandled 'statement has been finalized' in engine.test.ts).
Status: fix in control.ts (endUnrun tracks the end), test keeps its cancel promise, regression test close_waits_for_a_queued_cancel.
Next step: run engine.test.ts + control.test.ts on a build host (with and without the control.ts fix: the new test must fail without it), typecheck, Opus review, land.
Blockers/questions: none.
Last verification: none yet.

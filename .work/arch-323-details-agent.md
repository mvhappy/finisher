# arch-323-details-agent

Goal: D51 Task 4b (#323): typed, closed details for the 51 `agent` error codes.

## Status
- 48 typed (`crates/fin-errors/src/codes/agent/*.rs`); AUTO_MERGE_UNAVAILABLE, SECRET_STORE_BUSY, SANDBOX_SOCKETS_EXPOSED Open.
- Plan's 4b "As built" line written. Not merged (the coordinator merges into sp4c-edit-breadth).

## Next step
- Coordinator: merge with 4a/4e (untyped.txt, DETAIL_KEYS overlap), `pnpm regen --merge` on conflicts.

## Blockers/questions
- cli_output_schema `exercised_invocations_pass_their_check` fails on media.pcm `chunks` (fin's output type lacks the field 0bc7c8e05 added); outside this diff.

## Last verification
- 115 finisherd test files strict (FIN_STRICT_ERRORS=1), 20 batches: green after fixes; reruns green.
- fin cli tests strict + FIN_REQUIRE_SERVER: cli_agent/approval/apply/apply_paper/asset_add/workspace/context/transcript/alias/jobs_online ok; cli_output_schema 1 failure (above).

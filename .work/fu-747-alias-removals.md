# fu-747-alias-removals

## Goal
#747 owner rulings: Q1 decision records carry the spelling (no journal/audit change);
Q2 explicit `--removes` at publish and removals held to the retire window.

## Status
- Q2: command_history Gate {history, removes}; removedEarly, notRemoved; fix texts (bare-name
  hint for a full spelling); editor publish_removing, backports held too; fin-plugin
  `registry publish --removes`; errors regen: done.
- Q1: a CLI harness's `fin @id <old>` through Bash is a provider request, already recorded as an
  `approval` node with its input. The gap was a chain-level lift (built-in agent, MCP): a
  remembered allow lifting an ask in `commandRules` wrote no record. Fixed: `lifts` port
  (`agent/lift-record.ts`) appends an `approval` node `by: policy, reason: remembered` with
  `spelling`; open payload, no schema change.
- Spec: sp8 §3.8 item 6, arch D54; calledAs note at `plugin.command` in fin-core kinds.rs.

## Next step
Review and merge into sp4c-edit-breadth; close #747 citing the merge.

## Blockers/questions
None.

## Last verification
2026-11-25 at a6bed9f56: cargo test fin-registry/fin-plugin-api/fin-errors/fin-plugin-cli 351 ok;
vitest agent-rules, agent-rules-args, agent-approvals, plugins-command-names,
agent-plugin-aliases 95/95; finisherd tsc ok; pnpm gates 56/56.

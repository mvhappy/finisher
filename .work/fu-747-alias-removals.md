# fu-747-alias-removals

## Goal
#747 owner rulings: Q1 decision records carry the spelling (no journal/audit change);
Q2 explicit `--removes` at publish and removals held to the retire window.

## Status
- Q2: command_history Gate {history, removes}; removedEarly, notRemoved; fix texts; editor
  publish_removing; fin-plugin `registry publish --removes`; errors regen: done.
- Q1: ruling written in sp8 §3.8 item 6; calledAs note at `plugin.command` in fin-core kinds.rs.
- Spec: sp8 §3.8 item 6, arch D54 row: done.

## Next step
Owner: decide whether a remembered-allow-lifted plugin command call gets a decision record.

## Blockers/questions
- Q1 finding: a call a remembered allow lifts writes no decision record at all (commandRules
  returns no opinion), so nothing records its spelling; adding one is a new record, not a field.

## Last verification
See the branch's final commit.

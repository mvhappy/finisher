# fu-508-harness-ask-remembered

Goal: #508, remembered-allow cases never get the late-probe card under load.

Status: cause traced to the request path probe's 100 ms wait, not RuleStore (its reads are synchronous SQLite, no cache or watch). agent-harness-ask already holds the probe clock (a50d6c2ce, #589, landed after the run #508 saw); this branch does the same for agent-harness-runtime, seen failing the same way here.

Next step: review and land into sp4c-edit-breadth; close #508 citing a50d6c2ce and this merge.

Blockers/questions: other files that ask path probes without a held clock may flake the same way (agent-permissions, agent-path-rules, agent-claude-permissions, agent-builtin-rules, ...); not observed failing, so left for an issue.

Last verification: with a clock whose 100 ms passes at once, harness-ask's two cases get ask/harness and harness-runtime's S1 case remember:false; with the held clock 51/51, 5 runs at load ~43; finisherd tsc clean.

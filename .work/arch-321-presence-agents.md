# arch-321-presence-agents

Goal: D50 plan Task 8 (#321): the server authors agent sessions' presence (where they work).
Status: implemented and committed; targeted vitest green (98/98), tsc clean.
Next step: gates (`node scripts/gates.mjs`); hand back to lane D for review and merge.
Blockers/questions: vitest globalSetup cannot link fin-workers here (codec submodules absent): tests ran with a config without the build setups.
Last verification: agent-presence, presence, presence-rpc, agent-runtime, agent-harness-runtime, handlers-assembly: 98 passed.

# arch-321-presence-agents

Goal: D50 plan Task 8 (#321): the server authors agent sessions' presence (where they work).
Status: implemented in de3cfbd8e; awaiting lane-D review and merge into sp4c-edit-breadth.
Next step: review; on merge, open items below become issues (or are dropped).
Blockers/questions: vitest globalSetup cannot link fin-workers here (codec submodules absent): tests ran with a config without the build setups.
Open: plan Task 9's harness fixture (a fake-script turn that commits) is Task 9's, not built here.
Last verification: vitest agent-presence, presence, presence-rpc, agent-runtime, agent-harness-runtime, handlers-assembly: 98 passed; tsc clean; gates 55/55.

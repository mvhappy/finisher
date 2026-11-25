# fu-470-claude-shell-banner

Goal: #470, bash_cannot_answer_approval's scripted command never crashes on the fin-node binary, and a crash shows what the command wrote.

Status: fix committed: the command gets this run's FIN_NODE_BINARY_DIR (the CLI's environment drops it, so it loaded the checkout's production binary, absent or stale); the test fails with the command's whole output, stderr included, instead of a JSON SyntaxError.

Next step: review and land into sp4c-edit-breadth; close #470 citing the merge.

Blockers/questions: the original Linux crash's stderr was never captured; the load-only crash is attributed, not proven (see the commit).

Last verification: before: 16/16 runs crash ("no native binary for darwin-arm64", Node banner) in a checkout without the production binary; after: 9/9 runs of the file pass, 8 of them at load average 88-118; finisherd tsc clean.

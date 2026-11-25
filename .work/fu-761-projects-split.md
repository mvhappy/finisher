# fu-761-projects-split

Goal: #761. Split `apps/finisherd/src/projects.ts` (600 lines) without changing behaviour, and
fire the plugin roots signal when the probe ledger's pending folders change.

Status: built. The shape and options moved to `project-registry-shape.ts`, and `rootsChanged` is
unfolded. `ProbeLedger.onPendingChange` reaches `pluginRootsChanged` through
`media.onPendingFolders`, not through `projects.rootsChanged`, whose `Engine.setRoots` rescans fonts.

Review fixes: a throwing pending listener is skipped (`vetted.ts` `#changed`); the log roots
resolve a folder once while it stays a root, drop only those that left, and ignore a signal a
source's own read fires (`plugins/host/log.ts` `refresh`); spec sp8 §3.5 updated.

Next step: re-review, then merge into sp4c-edit-breadth.

Blockers/questions: none.

Last verification: vitest media-vetted, plugins-log-scrub, plugins-hooks, projects (89 passed, 1 skipped); tsc; pnpm gates (57 passed).

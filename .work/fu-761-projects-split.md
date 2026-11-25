# fu-761-projects-split

Goal: #761. Split `apps/finisherd/src/projects.ts` (600 lines) without changing behaviour, and
fire the plugin roots signal when the probe ledger's pending folders change.

Status: built. The shape and options moved to `project-registry-shape.ts`, and `rootsChanged` is
unfolded. `ProbeLedger.onPendingChange` reaches `pluginRootsChanged` through
`media.onPendingFolders`, not through `projects.rootsChanged`, whose `Engine.setRoots` rescans fonts.

Next step: review, then merge into sp4c-edit-breadth.

Blockers/questions: none.

Last verification: vitest media-vetted, plugins-log-scrub, plugins-hooks, projects (87 passed, 1 skipped); tsc; pnpm gates (57 passed).

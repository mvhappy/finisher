# Process decisions

Owner decisions about how the repository is run: CI, tracking, branches and commits. Design decisions live in the specs under `docs/specs/`.

## CI, tracker, branches and commits (readiness audit D7)

- **Decided (owner, 2026-11-16):** `main` is fast-forwarded to the integration branch and CI runs on it; the owner approves the push commands separately. A gate refuses `wip` commits (`scripts/check-commit-messages.mjs`, in `pnpm gates`; readiness audit XCUT-12). Merged branches are deleted only from a list the owner approves.
- **Decided (owner, 2026-11-16), replaced 2026-11-18:** the single task tracker was to be split into per-stream files under `docs/tasks/`, with an index of 200 lines or fewer.
- **Decided (owner, 2026-11-18), replacing the split above:** the in-repository task tracker is retired. Its open items become issues in the project's Gitea repository, where the backlog now lives; owner decisions live in the spec that owns the topic, or, where no spec fits, in a dated note under `docs/decisions/`.

## Branches that carry `wip` subjects

- **Decided (owner, 2026-11-17):** a branch made before the commit-message gate that still holds `wip(...)` subjects is rebuilt as `<branch>-v2` with only those subjects reworded (identical trees, so no force-push), and its task branches as `-v2` too. The old branches are deleted once the `-v2` branch has landed.

## CI runs

- **Decided (owner, in force by 2026-11-14; date not recorded):** CI runs are paused for now: CI jobs are still written (for example the sandbox suites in `ci.yml`), but not run.
- **Decided (owner, 2026-11-18):** the owner confirmed that the CI pause stays in force for now, ahead of D7's "point CI at main"; CI jobs are still written but not run.

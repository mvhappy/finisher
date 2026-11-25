# d51-t3b-class: D51 Task 3b, an optional `class` on the wire (#323, #704)

Goal: plan `docs/superpowers/plans/2026-11-23-arch-errors.md` Task 3b. Server stamps `class` from
its catalogue row; readers use it only for a code they do not know; unknown class or none is
`internal`. Final commit: `feat(errors): an optional class on the wire for codes a reader does not know (#323)`.

Status:
- Done: reader side; server stamp (`strict-errors.ts` `wireJson`, protocol, HTTP front, media
  route); fin output types and nested-error exits; contracts `FinErrorDataSchema.class`; the
  Effect-free `error-class.ts` (contracts + preview copy, drift-gated); preview retry; spec,
  client-gates criterion, plan ticks and As built.

Next step: recapture RPC fixtures (`pnpm --filter finisherd capture-rpc-fixtures`); run
`FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast`, fin-core, clippy, tsc, gates; squash-free
final commit with the planned message.

Blockers/questions: none.

Last verification: contracts vitest (25 files) green; preview snapshot+wire green; finisherd
strict-errors, protocol, http-front, media-http, jobs-stored-shapes, jobs-rpc, plugins-errors,
plugins-commands, console, console-protocol, agent-session, agent-console green; `cargo test -p
fin --bins` 343 passed; `node scripts/check-registry.mjs` exit 0.

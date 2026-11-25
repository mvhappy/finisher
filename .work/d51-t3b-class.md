# d51-t3b-class: D51 Task 3b, an optional `class` on the wire (#323, #704)

Goal: plan `docs/superpowers/plans/2026-11-23-arch-errors.md` Task 3b. Server stamps `class` from
its catalogue row; readers use it only for a code they do not know; unknown class or none is
`internal`. Final commit: `feat(errors): an optional class on the wire for codes a reader does not know (#323)`.

Status:
- Done (3b.1 + 3b.2, reader side): `CoreError.class` (fin-core, serde default, skipped when
  absent); `fin`'s client keeps it; `output::exit_code(code, class)`; contracts `FinError.class`,
  `classOf(code, wireClass?)`, `exitCodeOf(code, wireClass?)`; tests beside each.
- Blocked: the server stamp and the preview, on two design questions (below).

Next step: once answered, stamp at one place shared by `protocol.ts` (client.write), the HTTP
front's `send` and the media route's `refuse`; preview `retryable`; then 3b.3 spec (arch §19
Spec correction 4, client-gates acceptance criterion) and 3b.4 verify.

Blockers/questions:
- Q1 stamp scope: (a, rec.) every error-shaped object except `warnings` entries; (b) only the
  failure a frame or body carries; (c) everything Task 3's walk sees, warnings included.
- Q2 preview's "known code": (a, rec.) an Effect-free generated class table the preview imports;
  (b) its own lists only.

Last verification: contracts vitest green; `cargo test -p fin-core --lib error::` green.

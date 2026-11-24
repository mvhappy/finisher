# xcut-230-handlers

Goal: registries plan Task 6 (#230), handler feature modules over one `HandlerCtx`
(`docs/superpowers/plans/2026-11-23-arch-registries.md`).

Status: Steps 1-4 done (pin, emitter + tests, assembly test, `handler-ctx.ts`, `rpcHandlers` on
18 modules, generated `handlers-index.ts`). `handlers.ts` keeps its inline handlers as the last
entry of `SERVED_MODULES`.

Next step: Step 5, move the inline handlers out by feature (`auth`, `server`, `project`,
`history`, `media`, `diagnostics`), each followed by `pnpm regen` and the suite; then Steps 6-8.

Blockers/questions:
- Landing is sequenced around `arch-350-approval-exact` and `arch-634-seen-on` (both edit `handlers.ts`).
- The pin (`apps/finisherd/test/handlers-pin.test.ts`, `fixtures/handlers-pin.json`) is deleted in Step 6.

Last verification: `pnpm gates` (55 passed); finisherd typecheck; pin, assembly, chain, protocol and 26 more feature suites
(296 passed); `node --test scripts/registries/handlers.test.mjs`; `check-registries.mjs`.

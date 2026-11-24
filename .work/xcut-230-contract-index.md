# xcut-230-contract-index

Goal: Task 3 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): contract feature modules (`packages/contracts/src/rpc/<feature>.ts`) for media, device, review and models, with the generated `rpc-index.ts`. Stacked on `xcut-230-generator`.

Status: implemented; pin held unchanged and is deleted; awaiting review.

Next step: review, then land after `xcut-230-generator`.

Blockers/questions:
- Deviation to confirm in review: scope vocabulary moved to leaf `scope-names.ts` (auth.ts -> scopes.ts was an init cycle once scopes.ts loads feature modules).

Last verification (2026-11-24): contracts vitest 148 passed, 1 skipped (server_entry_imports: no fin-node binary); check-typecheck clean; gate tests 839/840 (clippy_flags_each_disallowed_method: no default rustup toolchain on this Mac, fails on integration too).

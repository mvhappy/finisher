# arch-320-patch-stream

Goal: #320 (arch D50): patches.subscribe, a stream of entity-level patches (changed values).
Status: landing.
Next step: none on this branch.
Blockers/questions: none. Owner note: delivered as its own RPC rather than a `mode` field (P-4).
Parked files touched (additive): fin-core lib.rs, names_rpc.rs; fin-store lib.rs; fin-node index.js/.d.ts; rpc.ts, scopes.ts, diagnostics.ts, handlers.ts, command-of.ts, payloads.ts.
Last verification: full set 02:32–03:37 green (cargo workspace, pnpm 5527, gates 42/42, e2e) after merging integration; after the last merge tsc and 129 affected tests.

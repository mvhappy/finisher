# arch-320-patch-stream

Goal: #320 (arch D50): patches.subscribe, a stream of entity-level patches (changed values).
Status: plan Task 3 decided by the design review (no escalation); implementing.
Next step: 3.1–3.3 (Rust, delegated), then 3.4–3.7.
Blockers/questions: none. Owner note: delivered as its own RPC rather than a `mode` field (P-4).
Parked files touched (additive): fin-core lib.rs, names_rpc.rs; fin-store lib.rs; fin-node index.js/.d.ts; rpc.ts, scopes.ts, diagnostics.ts, handlers.ts, command-of.ts, payloads.ts.
Last verification: none yet.

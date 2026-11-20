# arch-320-patch-stream

Goal: #320 (arch D50): patches.subscribe, a stream of entity-level patches (changed values).
Status: implemented (3.1–3.6); review and full set running.
Next step: review findings; full set; land.
Blockers/questions: none. Owner note: delivered as its own RPC rather than a `mode` field (P-4).
Parked files touched (additive): fin-core lib.rs, names_rpc.rs; fin-store lib.rs; fin-node index.js/.d.ts; rpc.ts, scopes.ts, diagnostics.ts, handlers.ts, command-of.ts, payloads.ts.
Last verification: cargo test -p fin-core -p fin-store -p fin-node 2070 ok; fin-node storage 28; patch-stream 4; op-stream/storage/contracts from root 41+93; tsc clean. Follow-ups #344 (fin-node clippy), #345 (index.js at 600).

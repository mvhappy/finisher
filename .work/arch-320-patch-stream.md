# arch-320-patch-stream

Goal: #320 (arch D50): patches.subscribe, a stream of entity-level patches (changed values).
Status: implemented; seven review rounds, blockers fixed (last: the held page's budget holds under a steady hub); full set before landing.
Next step: land after the full set.
Blockers/questions: none. Owner note: delivered as its own RPC rather than a `mode` field (P-4).
Parked files touched (additive): fin-core lib.rs, names_rpc.rs; fin-store lib.rs; fin-node index.js/.d.ts; rpc.ts, scopes.ts, diagnostics.ts, handlers.ts, command-of.ts, payloads.ts.
Last verification: stream tests 23/23 (patch-stream-loop, op-stream, patch-stream); cargo -p fin-core -p fin-store -p fin-node 2070. Follow-ups #344 #345 #346 #347.

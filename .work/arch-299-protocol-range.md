# arch-299-protocol-range

Goal: #299 (arch D39): client protocol range in the hello and on the WebSocket; stream readers skip unknown members.
Status: implemented (plan Task 1, steps 1.1–1.6); independent review running.
Next step: address review findings; full set; land.
Blockers/questions: none.
Parked files touched (smallest additive edits): apps/finisherd/src/handlers.ts (hello mapping, 3 lines), crates/fin/tests/cli_render.rs (one new test).
Last verification: contracts protocol-range 5/5; finisherd hello-range, console-protocol, stream-tolerance, tickets, protocol, websocket, console pass (console stop test needs >5 s under load); cargo test -p fin cli_auth 12/12, cli_render 20/20; clippy -p fin clean; tsc clean.

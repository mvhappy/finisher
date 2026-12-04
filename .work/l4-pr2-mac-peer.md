# l4-pr2-mac-peer

## Goal
Fix the macOS-only failure of `agent-process-approval.test.ts` › `cannot clear itself through a
socket its exited child connected` (no `cause: peerGone`, :114).

## Status
- Cause confirmed on macOS: `LOCAL_PEERPID` (and `LOCAL_PEERTOKEN`) report the last process to
  use the client's end (send, receive, poll), not the connector. When the server's accept-time read ran
  after the handoff parent wrote, it pinned the live parent: no `peerGone`.
- Fix: the connector has one `server.hello` reply before the handover (the server pins the peer
  before answering anything). Docs corrected in `peer.rs`, `lib.rs`, `peer.d.ts`, `transport.ts`
  and the 7 spec's AM-Q6 walk and residuals (review nits applied). No product check changed.

## Next step
- Linux run of the agent-process test files (pc-worker), then land submit.

## Blockers/questions
- None.

## Last verification
- macOS: the file 10/10 quiet and 10/10 under 2x-CPU load; forced-late-accept probe fails before,
  passes after. `tsc -p` for finisherd and fin-node OK; `cargo fmt -p fin-node --check` OK.

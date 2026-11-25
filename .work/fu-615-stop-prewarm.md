# fu-615-stop-prewarm

Goal: #615. A server stopped right after start exits 0, not by the exit guard's SIGKILL; the strip-types load test leaves thread entries out.

Status: fix and tests committed; review pending.

Next step: review on a host with fresh native builds; rerun the issue's nine files there.

Blockers/questions: none.

Last verification: agent-path-worker (29/29), server-stop, server, websocket, agent-permissions, strip-types pass on Node 24.22.2 with borrowed native binaries; agent-sandbox-seams host_sandboxes_swept_at_start fails on the base too (borrowed binary suspected).

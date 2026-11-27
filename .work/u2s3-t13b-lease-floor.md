# u2s3-t13b-lease-floor

Goal: U2 stage 3 Task 13b (the lease_branches floor across restarts), per docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md.
Status: review round 1 and its re-check done (optional 1 fixed: the busy-wait restore is tested; optional 2 rejected). Ready to merge.
Next step: coordinator merges into sp4c-edit-breadth (not done here).
Blockers/questions: none.
Last verification: lease_floor 14/14 (restore removed -> the new test fails busy); clippy fin-store --all-targets --features test-hooks -D warnings clean; earlier at 06bc22e26: full fin-store test-hooks 1554/0/4, fin-node 360/0/1, gates 57/57.

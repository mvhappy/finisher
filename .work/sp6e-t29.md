# sp6e-t29: 6E Task 29, notices, fin status, undo and the caches (#827, lane l3)

## Goal
Plan 6E Task 29 (docs/superpowers/plans/2026-11-14-sub-project-6e-export.md): refresh notices, `fin status` refreshed list, undo of a refresh declines its fingerprint, old caches pinned until the undo horizon, new caches queued, journal holds no path; Batch I as-built notes in spec 6 and arch §6.7.

## Status
- Built test-first by the child (`media/refresh-after.ts`, fin-node `pinFingerprint`, `fin status` `autoRefreshed`, spec 6 §31, arch §6.7).

## Next step
Review on claudeAgent_claude_oleh; merge integration; tests + gates; land with Task: #827; tasks done 827.

## Blockers/questions
- Owner: a person has no client path to undo an automatic refresh (`system:refresh` stack; `fin undo` is the owner's, `history.revert` reverts merges). Spec 6 §31.2 records it as open.
- Owner: fin-store has no undo horizon; `refresh:<txId>` pins last until undo, asset removal or the server run ends.
- Analysis cache entries are not pinned (fin-node `analysis/store.rs` at 599 lines, cache outside the media wiring).

## Last verification
media-refresh-after (8), media-refresh*/proxy/vetted/pcm/cache/history + contracts output-conventions/scopes/envelopes: 227 passed; pnpm regen clean; cargo test -p fin-node --test media_cache 32 passed.

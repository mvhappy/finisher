# arch-d40-schema9

Goal: model step 8 -> 9 (arch D39 #298, D40 #301, #302): step classes, unknown members kept, asset identity/location, content-identity cache keys, client-op upcaster step.
Status: Tasks 1-16 built (specs 70ab7b8a0); batch 1 and batch 2/T12-14 reviews clean (Opus, claude-m; codex_o out to 11-29); fixing Task 8 review B1/B2 (merge of legacy copies, identical asset facts) and Tasks 11/15 review B2-B4 + N1-N4.
Next step: re-review the two fix rounds; batch 1 optionals (diffs seed-delete guard, basis lo probe, recovery-at-partial test); land (re-merge integration first if it moved: repoint third_party/skew-client.json to its last schema-8 commit).
Blockers/questions: none. Owner 2026-11-23 (#298): Q1 all four riders (Tx.seenRev; Tx.subject/stack; generator item; open transition kind+params) join the breaking 8 -> 9 step; Q2 schema 9 keeps m0012, U2 renumbers to m0013/m0014.
Open: Task 3 gaps - fin-wasm has no floor; additive derived tables stale under older writer.
Open: partial::mark replays newer rows on cold load, and a partial head reloads on another connection's write (cost); no end-to-end compaction preservation test; no end-to-end recovery case with a refused later branch (write_tests covers the rollback).
Open: asset-url.test.ts 'FileHandle closed during GC' unhandled errors also on base (issue after landing).
Open: media.folder.map has no console verb (owner calls it raw; relink UI is not this plan's) and writes no audit row (library.add does).
Open: all four riders merged (branches 1, 2, 4, 3); lane C items below.
Open: rider file split agreed 2026-11-23 (sent to lane C thread); A1 adds rider-member INVALID_FORMAT checks to record_v8 from lane C shapes and commits lane C Task 8 plan wording; lane C writes plugin features/SDK schema-9 entry incl. asset.hash/location/contentHash/AssetLocation/AssetRoot.
Open: fin asset add offline (no server) still refuses every probe; plan 9 point 3 wants project-folder files rooted offline.
Open: cargo build --workspace --all-targets not run in one go (host disk); every target built per crate and cargo check --workspace --all-targets is clean.
Open: tests still committing at schema 2 (refused SCHEMA_VERSION since Task 8): packages/fin-node/test (engine, eval, export-preflight, fonts, fonts-packs, history, journal-sources, media, render-facts, storage) and finisherd reviews-{authors,auto-merge,rewound,sweep}, agent-approvals; not run on this branch yet.
Open: host landlock fails finisherd library/stages (14), media-look (2) and fin server_status on integration too (checked 2026-11-24 on f78e305b7): host issue; asset-place source_mutated_during_copy takes ~9 s on integration too (5 s timeout).
Last verification: 2026-11-24 after integration merge b519831d3: cargo check ws ok; cargo test 13 crates ok but host-sandbox server_status; clippy -D warnings ok; fmt ok; finisherd typecheck ok; contracts 145 ok; finisherd targeted vitests ok but the host items above; gates rerun after the tasks.rs split.
Open: from arch-303-seen-rev-field (merged): subject_id_ok unwired until the identity seam (client subject/stack refusal is on arch-309-undo-person); events/intent.rs ignores seenRev/stack/subject (lane C, with seen-rev Task 3).
Open: cleanup at landing: wt-done the pc-worker worktree (Task 9 Rust) and the olhapi-t3code worktree (failed launch, host overloaded); merge-check scratch on worker1.
Open: Task 10 with the rider merges: preflight.ts EXPORT_UNDRAWN_KINDS gains generator (+test); layerFacts emits LAYER_UNAVAILABLE {notYet, transition, transitionKind} from RangeRefs.transitions (lane C branch 3); regenerate core-types once for all riders; apply lane C plan wording (Task 8 pts 9-10, tests 8.7-8.8, Files, Out of scope, Task 10, 16.1); record_v8/snapshot_v8 generator + transition refusals.
Open: from arch-309-* (merged): drop reviews/plan.ts `Entry = ReviewEntry & {stack?}` after Task 10 regen; subject plan 8.3/8.4 spec bullets + #309 close (lane C, after schema 9 lands); issue: may a live session redo a person's rollback (plan residual); D54 ledger items on #325.
Open: lane C plan line for Task 8 pt 9 (scope rule: client policy notYet, structural bounds in replay, notYet->NEWER_FORMAT for newer copies); fonts/scan.rs unpinned skips unresolved caption style (A1 call).
Open: lane C: generator_skew.rs pinned upcast(target 8) runner case belongs beside test 8.5 in upgrade/mod.rs (upcast is pub(crate)).
Open: lane C: plugins spec 10.4 grammar bullet waits on owner (readers decode wide KindName, manifests use kind_name_strict); scope rule (sp4 Task 3 note) owner confirmation pending.
Open: lane C: fin-workers struct-literal edits not run (only clippy with FIN_*_CHECK_ONLY=1); RESERVED_TRANSITION_KINDS agreement test when #315 lands.
Open: batch 2 residuals: Roots.project still from TS (fin-node 8 call sites); media.folder.map may write a second id at a held root (deliberate); folder claim survives a failed commit (harmless).
Open: Task 13 residuals: media cache pin_project keeps a converted asset's fp1 entries pinned while the project is open (ages out when closed; issue at landing); fin-media jobs/manifest.rs OriginalFile doc still says "path the user gave" (fix with a regen).
Open: template-check real-worker tests (9) + template-gate-server 1 need the worker profile; rerun with the rebuilt addon.
Open: Task 12 residuals: core-types fp doc hand-edited (run check-generated-types once batch 1/Tasks 11+15 land); catalog-size test uses a 32-hex fake fp, real 68-char fp likely over 1 KiB/file (pre-existing, issue at landing); catalog minReader 3 takes a library offline for older finisherd (intended).
Open: issue at landing: left_to_merge keeps listing merge-skipped 'present' records (identical asset.hash/conversion), so such branches never derive Merged; MergePlan::present not in MergeReport/wire.
Open: issues at landing: N-c a branch joining a shared hash job after settle copied its branches gets no commit until next open/commit; N-d agents get BRANCH_PROTECTED from fin asset hash on protected branches while ASSET_HASH_MISSING fix text points there; N-a media migration 0003 edited in place (dev control.db that ran old 0003 must be deleted).

//! The integration tests of fin-store, one binary (#1047): a test binary per file recompiled the
//! same generics at opt-level 3 117 times. Every tests/*.rs is a module here or a [[test]] of
//! its own in Cargo.toml (scripts/check-test-binaries.mjs). Mod lines only.
#[path = "additive.rs"]
mod additive;
#[path = "additive_basis.rs"]
mod additive_basis;
#[path = "additive_mark_at.rs"]
mod additive_mark_at;
mod additive_support;
#[path = "asset_log.rs"]
mod asset_log;
#[path = "binding.rs"]
mod binding;
#[path = "branch_authority.rs"]
mod branch_authority;
#[path = "branch_collide.rs"]
mod branch_collide;
#[path = "branch_follow.rs"]
mod branch_follow;
#[path = "branch_logs.rs"]
mod branch_logs;
#[path = "branch_maint.rs"]
mod branch_maint;
#[path = "branch_scope.rs"]
mod branch_scope;
#[path = "branches.rs"]
mod branches;
#[path = "chain.rs"]
mod chain;
#[path = "chain_props.rs"]
mod chain_props;
#[path = "chain_scenarios.rs"]
mod chain_scenarios;
mod chain_support;
#[path = "chain_transfer.rs"]
mod chain_transfer;
#[path = "checkpoints.rs"]
mod checkpoints;
#[path = "codec.rs"]
mod codec;
#[path = "collect.rs"]
mod collect;
#[path = "compact.rs"]
mod compact;
#[path = "compact_cleanup.rs"]
mod compact_cleanup;
#[path = "compact_unlocked.rs"]
mod compact_unlocked;
#[path = "copies_unmounted.rs"]
mod copies_unmounted;
#[path = "create.rs"]
mod create;
#[path = "devices.rs"]
mod devices;
#[path = "dir_cache.rs"]
mod dir_cache;
#[path = "drop_many.rs"]
mod drop_many;
#[path = "drops.rs"]
mod drops;
#[path = "expect_rev.rs"]
mod expect_rev;
#[path = "export.rs"]
mod export;
#[path = "fixture_4a.rs"]
mod fixture_4a;
#[path = "fixture_4b.rs"]
mod fixture_4b;
#[path = "fixtures_u2s1.rs"]
mod fixtures_u2s1;
#[path = "fixtures_u2s2.rs"]
mod fixtures_u2s2;
#[path = "fixtures_v9.rs"]
mod fixtures_v9;
#[path = "folder_io_gate.rs"]
mod folder_io_gate;
#[path = "folder_seam.rs"]
mod folder_seam;
#[path = "format_v2.rs"]
mod format_v2;
#[path = "format_v3.rs"]
mod format_v3;
#[path = "format_v4.rs"]
mod format_v4;
#[path = "guard.rs"]
mod guard;
#[path = "idem_branch.rs"]
mod idem_branch;
#[path = "idem_kind.rs"]
mod idem_kind;
#[path = "idem_principal.rs"]
mod idem_principal;
#[path = "idem_scope_history.rs"]
mod idem_scope_history;
#[path = "import.rs"]
mod import;
#[path = "integration.rs"]
mod integration;
#[path = "integration_lease.rs"]
mod integration_lease;
#[path = "integration_rebuild.rs"]
mod integration_rebuild;
#[path = "integration_rewind.rs"]
mod integration_rewind;
mod integration_support;
#[path = "lease_beat.rs"]
mod lease_beat;
#[path = "lease_branch.rs"]
mod lease_branch;
#[path = "lease_branch_acquire.rs"]
mod lease_branch_acquire;
#[path = "lease_branch_folder.rs"]
mod lease_branch_folder;
#[path = "lease_fence_pass.rs"]
mod lease_fence_pass;
#[path = "lease_files.rs"]
mod lease_files;
#[path = "lease_floor.rs"]
mod lease_floor;
#[path = "lease_idle.rs"]
mod lease_idle;
#[path = "lease_seam.rs"]
mod lease_seam;
#[path = "lease_status.rs"]
mod lease_status;
#[path = "lease_store_branch.rs"]
mod lease_store_branch;
#[path = "lease_store_branch_compact.rs"]
mod lease_store_branch_compact;
#[path = "lease_switch.rs"]
mod lease_switch;
#[path = "lineage.rs"]
mod lineage;
#[path = "locked.rs"]
mod locked;
#[path = "measure.rs"]
mod measure;
#[path = "merge.rs"]
mod merge;
#[path = "migrations.rs"]
mod migrations;
#[path = "newer_lease.rs"]
mod newer_lease;
#[path = "old_layout.rs"]
mod old_layout;
#[path = "ordering_branch.rs"]
mod ordering_branch;
mod ordering_support;
#[path = "orphan.rs"]
mod orphan;
#[path = "orphan_back.rs"]
mod orphan_back;
#[path = "orphans.rs"]
mod orphans;
#[path = "patches_at.rs"]
mod patches_at;
#[path = "pick.rs"]
mod pick;
#[path = "present_marks.rs"]
mod present_marks;
#[path = "privacy.rs"]
mod privacy;
#[path = "project_at.rs"]
mod project_at;
mod props_common;
#[path = "props_devices.rs"]
mod props_devices;
#[path = "props_replay.rs"]
mod props_replay;
#[path = "rebuild.rs"]
mod rebuild;
#[path = "rebuild_safety.rs"]
mod rebuild_safety;
#[path = "records.rs"]
mod records;
#[path = "recover.rs"]
mod recover;
#[path = "recover_import.rs"]
mod recover_import;
#[path = "recover_marks.rs"]
mod recover_marks;
#[path = "recover_perf.rs"]
mod recover_perf;
#[path = "recover_retry.rs"]
mod recover_retry;
#[path = "relay.rs"]
mod relay;
#[path = "reserved_links.rs"]
mod reserved_links;
#[path = "reserved_links_maint.rs"]
mod reserved_links_maint;
#[path = "review_plan_include.rs"]
mod review_plan_include;
#[path = "scan.rs"]
mod scan;
#[path = "schema8_db.rs"]
mod schema8_db;
mod seam_support;
#[path = "seed_catching_up.rs"]
mod seed_catching_up;
#[path = "seed_live_rebuild.rs"]
mod seed_live_rebuild;
#[path = "seed_supersede.rs"]
mod seed_supersede;
#[path = "seed_supersede_light.rs"]
mod seed_supersede_light;
mod seed_support;
#[path = "seen_history.rs"]
mod seen_history;
#[path = "seen_rev.rs"]
mod seen_rev;
#[path = "segment_cut.rs"]
mod segment_cut;
#[path = "segments_missing.rs"]
mod segments_missing;
#[path = "served_floor.rs"]
mod served_floor;
#[path = "sqlite_engine.rs"]
mod sqlite_engine;
#[path = "storage_kind.rs"]
mod storage_kind;
#[path = "store.rs"]
mod store;
mod tagged_recover;
#[path = "tick_events.rs"]
mod tick_events;
#[path = "tick_unlocked.rs"]
mod tick_unlocked;
#[path = "tx_seen_rev.rs"]
mod tx_seen_rev;
#[path = "tx_via.rs"]
mod tx_via;
#[path = "undo.rs"]
mod undo;
#[path = "write_catching_up.rs"]
mod write_catching_up;
#[path = "write_outcome.rs"]
mod write_outcome;
#[path = "writer_bench.rs"]
mod writer_bench;
#[path = "writer_phases.rs"]
mod writer_phases;

//! The integration tests of fin-core, one binary (#1047): a test binary per file recompiled the
//! same generics at opt-level 3 149 times. Every tests/*.rs is a module here or a [[test]] of
//! its own in Cargo.toml (scripts/check-test-binaries.mjs). Mod lines only.
#[path = "analysis.rs"]
mod analysis;
#[path = "analysis_language.rs"]
mod analysis_language;
#[path = "analysis_words.rs"]
mod analysis_words;
#[path = "asset_hash_gate.rs"]
mod asset_hash_gate;
#[path = "asset_update.rs"]
mod asset_update;
#[path = "asset_update_history.rs"]
mod asset_update_history;
#[path = "audio_effects_registry.rs"]
mod audio_effects_registry;
#[path = "audio_fade_split.rs"]
mod audio_fade_split;
#[path = "branch.rs"]
mod branch;
#[path = "branch_logs.rs"]
mod branch_logs;
#[path = "caption_limits.rs"]
mod caption_limits;
#[path = "caption_merge_source.rs"]
mod caption_merge_source;
#[path = "caption_pin_skew.rs"]
mod caption_pin_skew;
#[path = "caption_rebase.rs"]
mod caption_rebase;
#[path = "caption_style_file.rs"]
mod caption_style_file;
#[path = "captions.rs"]
mod captions;
#[path = "captions_frozen.rs"]
mod captions_frozen;
#[path = "client_ahead.rs"]
mod client_ahead;
#[path = "committed_floor.rs"]
mod committed_floor;
mod common;
#[path = "compose.rs"]
mod compose;
#[path = "compose_styles.rs"]
mod compose_styles;
#[path = "conflict_footprints.rs"]
mod conflict_footprints;
#[path = "conflict_rules.rs"]
mod conflict_rules;
#[path = "content_language.rs"]
mod content_language;
#[path = "content_language_seen.rs"]
mod content_language_seen;
#[path = "content_map.rs"]
mod content_map;
#[path = "device_ids.rs"]
mod device_ids;
#[path = "diff_split.rs"]
mod diff_split;
#[path = "drops.rs"]
mod drops;
#[path = "eval_audio.rs"]
mod eval_audio;
#[path = "eval_audio_effects.rs"]
mod eval_audio_effects;
#[path = "eval_audio_nested.rs"]
mod eval_audio_nested;
#[path = "eval_audio_preroll.rs"]
mod eval_audio_preroll;
#[path = "eval_caption_paint.rs"]
mod eval_caption_paint;
mod eval_common;
#[path = "eval_frame.rs"]
mod eval_frame;
#[path = "eval_frame_masks.rs"]
mod eval_frame_masks;
#[path = "eval_interp.rs"]
mod eval_interp;
#[path = "eval_perf.rs"]
mod eval_perf;
#[path = "eval_slot_ids.rs"]
mod eval_slot_ids;
#[path = "events.rs"]
mod events;
#[path = "events_agent.rs"]
mod events_agent;
#[path = "events_agent_wire.rs"]
mod events_agent_wire;
#[path = "events_analysis.rs"]
mod events_analysis;
#[path = "events_auth.rs"]
mod events_auth;
#[path = "events_intent.rs"]
mod events_intent;
#[path = "events_media.rs"]
mod events_media;
#[path = "events_plugin.rs"]
mod events_plugin;
#[path = "events_plugin_file.rs"]
mod events_plugin_file;
#[path = "events_plugin_ui.rs"]
mod events_plugin_ui;
#[path = "events_redact.rs"]
mod events_redact;
#[path = "events_review.rs"]
mod events_review;
mod events_samples;
#[path = "generator_params.rs"]
mod generator_params;
#[path = "generator_skew.rs"]
mod generator_skew;
#[path = "generator_tracks.rs"]
mod generator_tracks;
#[path = "graphic_source.rs"]
mod graphic_source;
#[path = "history_depth.rs"]
mod history_depth;
#[path = "item_relink.rs"]
mod item_relink;
#[path = "item_relink_concurrent.rs"]
mod item_relink_concurrent;
mod keyed4c;
#[path = "keyframe_ids.rs"]
mod keyframe_ids;
#[path = "kind_param_recheck.rs"]
mod kind_param_recheck;
#[path = "layers_model.rs"]
mod layers_model;
#[path = "layout_faces.rs"]
mod layout_faces;
#[path = "mask_list_skew.rs"]
mod mask_list_skew;
#[path = "merge.rs"]
mod merge;
#[path = "merge_asset_files.rs"]
mod merge_asset_files;
#[path = "merge_limits.rs"]
mod merge_limits;
#[path = "merge_newer_policy.rs"]
mod merge_newer_policy;
#[path = "merge_present_marks.rs"]
mod merge_present_marks;
#[path = "merge_rerun_mode.rs"]
mod merge_rerun_mode;
#[path = "model.rs"]
mod model;
#[path = "newer_format.rs"]
mod newer_format;
#[path = "normalize.rs"]
mod normalize;
#[path = "not_yet_order.rs"]
mod not_yet_order;
#[path = "ops_asset_location.rs"]
mod ops_asset_location;
#[path = "ops_asset_reprobe.rs"]
mod ops_asset_reprobe;
#[path = "ops_captions.rs"]
mod ops_captions;
#[path = "ops_close_range.rs"]
mod ops_close_range;
#[path = "ops_effects_keyframes.rs"]
mod ops_effects_keyframes;
#[path = "ops_fonts.rs"]
mod ops_fonts;
#[path = "ops_item.rs"]
mod ops_item;
#[path = "ops_library.rs"]
mod ops_library;
#[path = "ops_mask.rs"]
mod ops_mask;
#[path = "ops_mask_list.rs"]
mod ops_mask_list;
#[path = "ops_modes.rs"]
mod ops_modes;
#[path = "ops_move_link.rs"]
mod ops_move_link;
#[path = "ops_nested.rs"]
mod ops_nested;
#[path = "ops_styles.rs"]
mod ops_styles;
#[path = "ops_table.rs"]
mod ops_table;
#[path = "ops_tracks.rs"]
mod ops_tracks;
#[path = "ops_transitions.rs"]
mod ops_transitions;
#[path = "overflow.rs"]
mod overflow;
#[path = "pack_effect_params.rs"]
mod pack_effect_params;
#[path = "paper_edit.rs"]
mod paper_edit;
#[path = "paper_left_behind.rs"]
mod paper_left_behind;
#[path = "params.rs"]
mod params;
#[path = "params_owned.rs"]
mod params_owned;
#[path = "patch.rs"]
mod patch;
#[path = "pick.rs"]
mod pick;
#[path = "pick_props.rs"]
mod pick_props;
#[path = "placement.rs"]
mod placement;
#[path = "plugin_model_text.rs"]
mod plugin_model_text;
#[path = "plugin_paths.rs"]
mod plugin_paths;
#[path = "plugin_redact_text.rs"]
mod plugin_redact_text;
#[path = "plugin_redact_value.rs"]
mod plugin_redact_value;
#[path = "props_apply.rs"]
mod props_apply;
#[path = "props_builders.rs"]
mod props_builders;
#[path = "props_history.rs"]
mod props_history;
#[path = "props_history_4c.rs"]
mod props_history_4c;
#[path = "props_ops_4c.rs"]
mod props_ops_4c;
#[path = "props_places.rs"]
mod props_places;
#[path = "props_rebase_4c.rs"]
mod props_rebase_4c;
#[path = "rebase.rs"]
mod rebase;
#[path = "rebase_anchors.rs"]
mod rebase_anchors;
#[path = "rebase_close_range.rs"]
mod rebase_close_range;
#[path = "rebase_modes.rs"]
mod rebase_modes;
#[path = "rebase_moves.rs"]
mod rebase_moves;
#[path = "rebase_moves_props.rs"]
mod rebase_moves_props;
#[path = "rebase_props.rs"]
mod rebase_props;
#[path = "rebase_rerun_carve.rs"]
mod rebase_rerun_carve;
#[path = "record.rs"]
mod record;
#[path = "record_present.rs"]
mod record_present;
#[path = "replay.rs"]
mod replay;
#[path = "restore_conflicts.rs"]
mod restore_conflicts;
#[path = "restore_refs.rs"]
mod restore_refs;
#[path = "schema_omitted.rs"]
mod schema_omitted;
#[path = "seen_rev.rs"]
mod seen_rev;
#[path = "seen_rev_bench.rs"]
mod seen_rev_bench;
#[path = "seen_rev_close_range.rs"]
mod seen_rev_close_range;
#[path = "seen_rev_pos.rs"]
mod seen_rev_pos;
mod seen_support;
#[path = "shift_map.rs"]
mod shift_map;
#[path = "source_frame_modes.rs"]
mod source_frame_modes;
#[path = "strict_input.rs"]
mod strict_input;
#[path = "time.rs"]
mod time;
#[path = "tolerant.rs"]
mod tolerant;
#[path = "transcript_captions.rs"]
mod transcript_captions;
mod transcript_support;
#[path = "transition_params.rs"]
mod transition_params;
#[path = "transition_recheck.rs"]
mod transition_recheck;
#[path = "transition_skew.rs"]
mod transition_skew;
#[path = "tx_fields.rs"]
mod tx_fields;
#[path = "tx_via.rs"]
mod tx_via;
#[path = "undo.rs"]
mod undo;
mod undo_model;
#[path = "undo_redo_props.rs"]
mod undo_redo_props;
#[path = "undo_to_props.rs"]
mod undo_to_props;
#[path = "undo_to_work.rs"]
mod undo_to_work;
#[path = "upgrade_golden.rs"]
mod upgrade_golden;
#[path = "upgrade_golden_v10.rs"]
mod upgrade_golden_v10;
#[path = "upgrade_golden_v12.rs"]
mod upgrade_golden_v12;
#[path = "upgrade_golden_v13.rs"]
mod upgrade_golden_v13;
#[path = "upgrade_golden_v8.rs"]
mod upgrade_golden_v8;
#[path = "upgrade_v9_riders.rs"]
mod upgrade_v9_riders;
#[path = "view_range.rs"]
mod view_range;

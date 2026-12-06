//! The integration tests of fin, one binary (#1047): a test binary per file recompiled the same
//! generics at opt-level 3 68 times. Every tests/*.rs is a module here or a [[test]] of its own in
//! Cargo.toml (scripts/check-test-binaries.mjs). Mod lines only.
#[path = "agent_env.rs"]
mod agent_env;
#[path = "agent_paths.rs"]
mod agent_paths;
#[path = "agent_session.rs"]
mod agent_session;
#[path = "analysis_seed.rs"]
mod analysis_seed;
#[path = "catalogue_details.rs"]
mod catalogue_details;
#[path = "cli_7g_flags.rs"]
mod cli_7g_flags;
#[path = "cli_agent.rs"]
mod cli_agent;
#[path = "cli_alias.rs"]
mod cli_alias;
#[path = "cli_apply.rs"]
mod cli_apply;
#[path = "cli_apply_paper.rs"]
mod cli_apply_paper;
#[path = "cli_approval.rs"]
mod cli_approval;
#[path = "cli_asset_add.rs"]
mod cli_asset_add;
#[path = "cli_asset_refresh.rs"]
mod cli_asset_refresh;
#[path = "cli_asset_refresh_undo.rs"]
mod cli_asset_refresh_undo;
#[path = "cli_auth.rs"]
mod cli_auth;
#[path = "cli_batch.rs"]
mod cli_batch;
#[path = "cli_bounded.rs"]
mod cli_bounded;
#[path = "cli_captions.rs"]
mod cli_captions;
#[path = "cli_context.rs"]
mod cli_context;
#[path = "cli_diagnostics.rs"]
mod cli_diagnostics;
#[path = "cli_diagnostics_online.rs"]
mod cli_diagnostics_online;
#[path = "cli_drop.rs"]
mod cli_drop;
#[path = "cli_edit.rs"]
mod cli_edit;
#[path = "cli_edit_online.rs"]
mod cli_edit_online;
#[path = "cli_endpoint_tcp.rs"]
mod cli_endpoint_tcp;
#[path = "cli_fonts.rs"]
mod cli_fonts;
#[path = "cli_guide.rs"]
mod cli_guide;
#[path = "cli_hardening.rs"]
mod cli_hardening;
#[path = "cli_history.rs"]
mod cli_history;
#[path = "cli_history_lost.rs"]
mod cli_history_lost;
#[path = "cli_idem_echo.rs"]
mod cli_idem_echo;
#[path = "cli_idem_guard.rs"]
mod cli_idem_guard;
#[path = "cli_idem_semantics.rs"]
mod cli_idem_semantics;
#[path = "cli_jobs_online.rs"]
mod cli_jobs_online;
#[path = "cli_library.rs"]
mod cli_library;
#[path = "cli_listen.rs"]
mod cli_listen;
#[path = "cli_log.rs"]
mod cli_log;
#[path = "cli_look_fit_online.rs"]
mod cli_look_fit_online;
#[path = "cli_look_online.rs"]
mod cli_look_online;
#[path = "cli_mask.rs"]
mod cli_mask;
#[path = "cli_models.rs"]
mod cli_models;
#[path = "cli_nested.rs"]
mod cli_nested;
#[path = "cli_note.rs"]
mod cli_note;
#[path = "cli_offline.rs"]
mod cli_offline;
#[path = "cli_online.rs"]
mod cli_online;
#[path = "cli_output_schema.rs"]
mod cli_output_schema;
#[path = "cli_output_volume.rs"]
mod cli_output_volume;
#[path = "cli_project_list.rs"]
mod cli_project_list;
#[path = "cli_render.rs"]
mod cli_render;
#[path = "cli_render_diag.rs"]
mod cli_render_diag;
#[path = "cli_review.rs"]
mod cli_review;
#[path = "cli_schema_flags.rs"]
mod cli_schema_flags;
#[path = "cli_schema_registry.rs"]
mod cli_schema_registry;
#[path = "cli_seen.rs"]
mod cli_seen;
#[path = "cli_seen_live.rs"]
mod cli_seen_live;
#[path = "cli_seen_write.rs"]
mod cli_seen_write;
#[path = "cli_server.rs"]
mod cli_server;
#[path = "cli_settings.rs"]
mod cli_settings;
#[path = "cli_settings_online.rs"]
mod cli_settings_online;
#[path = "cli_transcript.rs"]
mod cli_transcript;
#[path = "cli_transcript_run.rs"]
mod cli_transcript_run;
#[path = "cli_view.rs"]
mod cli_view;
#[path = "cli_workspace.rs"]
mod cli_workspace;
mod minted;
#[path = "plugin_cmd.rs"]
mod plugin_cmd;
#[path = "plugin_command.rs"]
mod plugin_command;
#[path = "plugin_enable_project.rs"]
mod plugin_enable_project;
#[path = "plugin_file.rs"]
mod plugin_file;
#[path = "rpc_contract.rs"]
mod rpc_contract;
#[path = "server_setup.rs"]
mod server_setup;
mod support;
mod tagged;
#[path = "workflow_step_rpcs.rs"]
mod workflow_step_rpcs;

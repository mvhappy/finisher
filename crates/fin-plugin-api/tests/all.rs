//! The integration tests of fin-plugin-api, one binary (#1047): a test binary per file recompiled
//! the same generics at opt-level 3 33 times. Every tests/*.rs is a module here or a [[test]] of
//! its own in Cargo.toml (scripts/check-test-binaries.mjs). Mod lines only.
#[path = "analyze_protocol.rs"]
mod analyze_protocol;
#[path = "analyzers.rs"]
mod analyzers;
#[path = "approval.rs"]
mod approval;
#[path = "artifact_kinds.rs"]
mod artifact_kinds;
#[path = "codec_manifest.rs"]
mod codec_manifest;
#[path = "command_aliases.rs"]
mod command_aliases;
#[path = "command_fields.rs"]
mod command_fields;
#[path = "command_history.rs"]
mod command_history;
#[path = "consumable.rs"]
mod consumable;
#[path = "customise_keys.rs"]
mod customise_keys;
#[path = "customise_schema.rs"]
mod customise_schema;
mod definitions_corpus;
#[path = "definitions_role.rs"]
mod definitions_role;
#[path = "definitions_saved_prompt.rs"]
mod definitions_saved_prompt;
#[path = "file_commands.rs"]
mod file_commands;
#[path = "file_protocol.rs"]
mod file_protocol;
#[path = "handbook.rs"]
mod handbook;
#[path = "handles.rs"]
mod handles;
#[path = "hook_protocol.rs"]
mod hook_protocol;
#[path = "host_api_features.rs"]
mod host_api_features;
#[path = "host_api_pre_read.rs"]
mod host_api_pre_read;
#[path = "licence.rs"]
mod licence;
#[path = "manifest.rs"]
mod manifest;
#[path = "media_files.rs"]
mod media_files;
#[path = "media_manifest.rs"]
mod media_manifest;
#[path = "model_languages.rs"]
mod model_languages;
#[path = "models_gate.rs"]
mod models_gate;
#[path = "node_excluded.rs"]
mod node_excluded;
#[path = "panel_tables.rs"]
mod panel_tables;
#[path = "permission.rs"]
mod permission;
#[path = "platform_excluded.rs"]
mod platform_excluded;
#[path = "protocol.rs"]
mod protocol;
#[path = "provenance.rs"]
mod provenance;
#[path = "slots_manifest.rs"]
mod slots_manifest;
#[path = "stage_abi.rs"]
mod stage_abi;
#[path = "stage_abi_validate.rs"]
mod stage_abi_validate;
#[path = "stage_abi_view.rs"]
mod stage_abi_view;
mod support;
#[path = "ui_calls.rs"]
mod ui_calls;
#[path = "ui_editors_cards.rs"]
mod ui_editors_cards;
#[path = "ui_expr.rs"]
mod ui_expr;
#[path = "ui_handles_tools.rs"]
mod ui_handles_tools;
#[path = "ui_keys.rs"]
mod ui_keys;
#[path = "ui_labels.rs"]
mod ui_labels;
#[path = "ui_layouts.rs"]
mod ui_layouts;
#[path = "ui_manifest.rs"]
mod ui_manifest;
#[path = "ui_overlays.rs"]
mod ui_overlays;
#[path = "ui_parity.rs"]
mod ui_parity;
#[path = "ui_selection.rs"]
mod ui_selection;
#[path = "ui_slot_own.rs"]
mod ui_slot_own;
#[path = "ui_themes.rs"]
mod ui_themes;
#[path = "ui_vocab.rs"]
mod ui_vocab;
#[path = "validate.rs"]
mod validate;
#[path = "validate_agent_content.rs"]
mod validate_agent_content;
#[path = "validate_command_text.rs"]
mod validate_command_text;
#[path = "validate_manifest_only.rs"]
mod validate_manifest_only;
#[path = "workflow_step_args.rs"]
mod workflow_step_args;
#[path = "workflow_steps.rs"]
mod workflow_steps;
#[path = "workflows.rs"]
mod workflows;

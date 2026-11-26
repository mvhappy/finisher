# sp8c-e20a-cli

Goal: 8C Task 20a (#684): fin transcript show|cut|keep, caption import --from-transcript, caption resync, analysis get|marks|status, models ls|fetch; shared transcript reader crates/fin/src/transcripts.rs (for 7G Task 5).

Status: built, reviewed (Opus 5.5; findings 1-4, 6 fixed, 5 rejected), integration merged.

Next step: land into sp4c-edit-breadth; comment #684, #728, #364.

Blockers/questions: none. 7G Task 5 (sp7g-b5-paper) not on Gitea: it should use transcripts::fetch and transcript::paper_out.

Last verification (after merging integration): cargo test -p fin --bin fin, --test cli_transcript/analysis_seed/catalogue_details/cli_captions/cli_output_schema/cli_schema_registry ok; fin-errors ok; clippy ok; fmt ok; vitest output-conventions ok; gates 56/57 (check-worker-spawn: #364's test_alone.rs on integration).

# sp8c-e20a-cli

Goal: 8C Task 20a (#684): fin transcript show|cut|keep, caption import --from-transcript, caption resync, analysis get|marks|status, models ls|fetch; shared transcript reader crates/fin/src/transcripts.rs (for 7G Task 5).

Status: built; tests, docs (plan As-built, arch §9) done; targeted checks green before review.

Next step: Opus review of the diff; merge latest integration; rerun checks; gates; land.

Blockers/questions: none. 7G Task 5 (sp7g-b5-paper) not on Gitea: it should use transcripts::fetch and transcript::paper_out.

Last verification: cargo test -p fin --bin fin, --test cli_transcript/analysis_seed/catalogue_details/cli_captions/cli_output_schema/cli_schema_registry ok; fin-errors ok; clippy ok; fmt ok.

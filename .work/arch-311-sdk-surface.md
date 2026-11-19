# arch-311-sdk-surface (#311, arch D45)

Goal: curated `fin_plugin_sdk::model` re-export with a recorded-set gate; host upcasts older plugins' ops through `fin_core::upgrade::client_ops` (plan Task 3).

Status: plan and Fable review done; implementing test-first.

Next step: tests (sdk public_api, fin-core client_ops, fin-node plugin_calls), then code, specs.

Parked-file edits: crates/fin-core/src/upgrade/mod.rs (sp7g-d9-model): one `pub mod client_ops;` line only.

For whoever lands after sp7g-d9-model / sp6e-j (host API 1.5.0): sp7g-d9-model's new op payload types (asset.update) join `fin_plugin_sdk::model` with a new `public-api.json` entry at 1.5.0; `client_ops` needs nothing (it reads CLIENT_TX_IDENTITY_FROM).

Blockers/questions: none.

Last verification: none yet.

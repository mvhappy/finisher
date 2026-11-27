//! `model.fetch` (8C Decision 26): one entry per model fetch, from the fetcher's
//! [`FetchReport`]. The model is named by fin-core's `analysis_payload` (a bundled plugin's
//! listed model by its table name, any other keyed-hashed over `<plugin id>:<model id>`);
//! no URL or file name is recorded. Nothing is built while the journal is off.

use std::path::{Path, PathBuf};

use fin_core::events::Source;
use fin_core::events::payloads::{PluginKeys, analysis_payload};
use serde_json::json;

use super::fetch::FetchReport;

pub(crate) struct FetchLog {
    /// The server data, canonical ([`crate::journal::server_key`]), computed once.
    server_data: PathBuf,
}

impl FetchLog {
    pub(crate) fn new(server_data: &Path) -> FetchLog {
        FetchLog {
            server_data: crate::journal::server_key(server_data),
        }
    }

    pub(crate) fn record(&self, r: &FetchReport) {
        let j = crate::journal::for_key(&self.server_data);
        let Some(purposes) = j.gate() else {
            return;
        };
        let keys = PluginKeys {
            hash: &|s| j.hash(s),
            id_ref: &|s| j.id_ref(s),
            training: purposes.has_training(),
        };
        let mut raw = json!({
            "model": r.spec.id,
            "bytes": r.bytes,
            "outcome": r.outcome,
            "resumed": r.resumed,
            "micros": r.micros,
        });
        if let Some(code) = &r.code {
            raw["code"] = json!(code);
        }
        if let Ok(Some(p)) = analysis_payload("model.fetch", 1, &r.spec.plugin, raw, Some(&keys)) {
            j.record(Source::FinNode, None, p);
        }
    }
}

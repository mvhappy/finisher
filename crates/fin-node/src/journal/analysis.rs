//! The analysis entries (8C Decision 26): `finisherd` hands the raw plugin id and a raw payload
//! to [`JournalHandle::record_analysis`], which names the analyzer and models by their table
//! name or the journal's keyed hash (built by fin-core's `analysis_payload`, tested in
//! `fin-core/tests/events_analysis.rs`), so the key never reaches TypeScript and no raw id of a
//! non-bundled plugin reaches the journal.
//!
//! - `analysis.run` kv 1, source `finisherd`;
//! - `model.fetch` kv 2 (8C Task 29: a `cancelled` outcome) is recorded by the model fetcher itself (`models/fetch_log.rs`, source
//!   `finNode`); this call refuses it, so `finisherd` cannot write an entry that claims to come
//!   from fin-node.
//!
//! Off, nothing is built or hashed.

use fin_core::events::Source;
use fin_core::events::payloads::{PluginKeys, analysis_payload};
use napi_derive::napi;
use serde_json::Value;

use super::{JournalHandle, event_invalid, parse};
use crate::reject;

#[napi]
impl JournalHandle {
    /// Records an `analysis.run` kv 1 of plugin `plugin_id` (`@publisher/name`), `payload_json`
    /// raw as `analysis_payload` documents, source `finisherd`. Throws `EVENT_INVALID` (also for
    /// any other kind, `model.fetch` included), `EVENT_KIND_UNKNOWN`; off, it builds nothing.
    #[napi(catch_unwind)]
    pub fn record_analysis(
        &self,
        kind: String,
        kv: u32,
        plugin_id: String,
        payload_json: String,
    ) -> napi::Result<()> {
        if kind != "analysis.run" {
            return Err(event_invalid("recordAnalysis takes analysis.run only"));
        }
        let Some(purposes) = self.journal.gate() else {
            return Ok(());
        };
        let kv = u16::try_from(kv).map_err(|_| event_invalid("kv is out of range"))?;
        let payload: Value = parse("analysis payload", &payload_json)?;
        let j = &self.journal;
        let keys = PluginKeys {
            hash: &|s| j.hash(s),
            id_ref: &|s| j.id_ref(s),
            training: purposes.has_training(),
        };
        if let Some(p) =
            analysis_payload(&kind, kv, &plugin_id, payload, Some(&keys)).map_err(reject)?
        {
            j.record(Source::Finisherd, None, p);
        }
        Ok(())
    }
}

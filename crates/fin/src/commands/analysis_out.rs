//! The `analysis` and `models` groups' answers (arch D54 outputs; plan 8C Task 20a), as the
//! read RPCs send them (`packages/contracts/src/analysis.ts`, `analysis-models.ts`): stored
//! types are `fin_core`'s (`Transcript`, `Mark`, `MarkSet`) and `fin-plugin-api`'s (`ModelInfo`).

use std::collections::BTreeMap;

use fin_core::analysis::{Mark, MarkSet, Transcript};
use fin_plugin_api::ModelInfo;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::item::out::resolved;
use crate::registry_output::UnixMs;

resolved! {
    /// `fin analysis get`: one page of a transcript (`transcript`, a slice of it: the items from
    /// `cursor`; `firstWord`, `firstSegment`, `firstSilence` where they start), its entry's
    /// fields and the analyzer that made it; `nextCursor` `null` after the last page.
    AnalysisGetOutput {
        pub artifact: String,
        pub kind: String,
        pub fingerprint: String,
        pub content_blake3: String,
        pub bytes: u64,
        pub duration_ms: u64,
        pub created_at: UnixMs,
        pub analyzer: String,
        pub analyzer_version: String,
        pub word_count: u64,
        pub cursor: u64,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub next_cursor: Option<u64>,
        pub first_word: u64,
        pub first_segment: u64,
        pub first_silence: u64,
        #[schemars(extend("x-stored" = true))]
        pub transcript: Transcript,
    }

    /// `fin analysis marks`: the marks of `set` in `[fromMs, toMs)`, `total` of them, every
    /// `every`-th kept.
    AnalysisMarksOutput {
        pub artifact: String,
        pub content_blake3: String,
        pub set: MarkSet,
        pub from_ms: u64,
        pub to_ms: u64,
        pub total: u64,
        pub every: u64,
        pub marks: Vec<Mark>,
    }

    /// `fin analysis status`: what the project can read (`ready`), the analyses in progress
    /// (`making`, empty until 8C's run half), and with `--cache` the cache's totals.
    AnalysisStatusOutput {
        pub ready: Vec<AnalysisReady>,
        pub making: Vec<AnalysisMaking>,
        #[serde(default)]
        pub cache: Option<AnalysisCacheTotals>,
    }

    /// An artifact the project can read: `served` (by ref) or the newest of its kind made from
    /// an asset's file (by asset and kind).
    AnalysisReady {
        pub artifact: String,
        pub kind: String,
        pub fingerprint: String,
        pub assets: Vec<String>,
        pub served: bool,
        pub bytes: u64,
        pub created_at: UnixMs,
        pub last_use_at: UnixMs,
    }

    /// An analysis in progress (none until 8C's run half).
    AnalysisMaking {
        pub artifact: String,
    }

    /// The cache's totals.
    AnalysisCacheTotals {
        pub artifacts: u64,
        pub bytes: u64,
        pub cap_bytes: u64,
        pub pinned_artifacts: u64,
        pub by_kind: BTreeMap<String, u64>,
    }

    /// `fin models ls` and `fin models fetch`: the models enabled plugins name.
    ModelsOutput {
        #[schemars(extend("x-stored" = true))]
        pub models: Vec<ModelInfo>,
    }
}

//! The analysis framework's error codes (plan 8C Global Constraints), by exit: split from
//! `output_codes.rs` like `output_codes_media.rs`. `output::exit_code` reads all three.

/// Conflict (exit 4): what was fetched or stored is not what was pinned.
pub(super) const ANALYSIS_CONFLICT_CODES: &[&str] = &[
    // A model file's bytes are not its pinned SHA-256 (8C Decision 10): `details.model`; a
    // fetched body, or a placed file found changed (`details.reason: digest |
    // changedWhileHashing | missing`). The model's files are deleted and fetched again.
    "MODEL_HASH_MISMATCH",
];

/// Unavailable (exit 5): a model is not usable now.
pub(super) const ANALYSIS_UNAVAILABLE_CODES: &[&str] = &[
    // A model download failed (8C Decision 10): `details.model`, `reason` (`http404`,
    // `network`, `privateAddress`, `origin`, `redirect`, `badRange`, `tooLarge`, …). Model
    // downloads connect directly: proxies are not used, and the fix says so.
    "MODEL_DOWNLOAD_FAILED",
    // Models an analysis needs are not on this server and `analysis.models.autoFetch` is off
    // (8C Decision 11): `details.models`; the fix names the fetch command.
    "MODEL_MISSING",
    // `models.rm` of a model a registered stage or a running job uses (8C Decision 21):
    // `details.stage` (a library stage, `analyze:<plugin>:<analyzer>`); of a model being
    // fetched or checked: `details.reason` (`fetching` or `verifying`) instead.
    "MODEL_IN_USE",
];

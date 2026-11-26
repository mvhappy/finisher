//! The analysis feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "analysis";

pub const CODES: &[Entry] = &[
    // A model file's bytes are not its pinned SHA-256 (8C Decision 10): `details.model`; a
    // fetched body, or a placed file found changed (`details.reason: digest |
    // changedWhileHashing | missing`). The model's files are deleted and fetched again.
    Entry::open(F, "MODEL_HASH_MISMATCH", Conflict),
    // A model download failed (8C Decision 10): `details.model`, `reason` (`http404`,
    // `network`, `privateAddress`, `origin`, `redirect`, `badRange`, `tooLarge`, `proxy`,
    // `proxyAuth`, `proxyConfig`, …). Model downloads honour HTTPS_PROXY, ALL_PROXY and
    // NO_PROXY, then the macOS and Windows proxy settings (#17); the fix names what to check.
    Entry::open(F, "MODEL_DOWNLOAD_FAILED", Unavailable),
    // Models an analysis needs are not on this server and `analysis.models.autoFetch` is off
    // (8C Decision 11): `details.models`; the fix names the fetch command.
    Entry::open(F, "MODEL_MISSING", Unavailable),
    // `models.rm` of a model a registered stage or a running job uses (8C Decision 21):
    // `details.stage` (a library stage, `analyze:<plugin>:<analyzer>`); of a model being
    // fetched or checked: `details.reason` (`fetching` or `verifying`) instead.
    Entry::open(F, "MODEL_IN_USE", Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "ANALYSIS_FAILED", Internal),
    Entry::open(F, "ANALYSIS_LANGUAGE_UNSUPPORTED", Internal),
];

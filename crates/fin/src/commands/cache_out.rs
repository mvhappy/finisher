//! The `cache` group's answers (arch D54 outputs, #325 Task 4c): the server's media cache as
//! `media.cache.status` and `media.cache.gc` send it (`fin-media`'s `CacheStatus`,
//! `RecipeUsage` and `CacheGcResult`, mirrored here: `fin` does not depend on `fin-media`).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::item::out::resolved;

resolved! {
    /// `fin cache status`: what the cache holds against its cap, entries with a pin, and each
    /// recipe's share.
    CacheStatusOutput {
        pub bytes: u64,
        pub entries_total: u64,
        pub cap_bytes: u64,
        pub pinned_total: u64,
        pub by_recipe: BTreeMap<String, RecipeUsage>,
    }

    /// One recipe's share of the cache.
    RecipeUsage {
        pub bytes: u64,
        pub entries_total: u64,
    }

    /// `fin cache gc`, the owner's (the server refuses `fin` `HUMAN_ONLY`; `finisherd cache gc`
    /// gets it): the entries evicted, the bytes freed and what the cache holds after.
    CacheGcOutput {
        pub evicted: u64,
        pub freed_bytes: u64,
        pub bytes: u64,
    }
}

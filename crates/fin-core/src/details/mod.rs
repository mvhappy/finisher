//! The typed details of the kernel's error codes (arch D51, #323 Task 4a): one type per code
//! fin-core raises, named by that code's row in the error catalogue (`fin-errors`
//! `codes/core.rs`, `codes/store.rs` for the store codes it raises), which exports it as JSON
//! Schema. A row refuses a key its type does not declare (in tests and `FIN_STRICT_ERRORS=1`),
//! so each type declares every key a raise site sends, in any crate or in the server, and every
//! key a relay adds to an error it did not make:
//! - apply names the op an error came from (`opIndex`, `apply::at_op`; also replay's and
//!   `record`'s binding checks), and `fin` the line of a `fin batch` input (`line`,
//!   `commands/mod.rs` `batch`, `builder.rs` `at_line`); a record the store imports from the
//!   project folder that does not apply names its `seq` and `segment` (fin-store
//!   `import/records.rs`);
//! - a stale commit's rebase (fin-store `commit.rs`) relays the error of its tx at the base with
//!   that `baseRev` (`rebase/engine.rs` `at_base`) and every error the rebase returns with the
//!   tx's `txId` (fin-store `with_tx_id`), so every type with `opIndex` declares both
//!   (`fin-errors` `tests/op_relays.rs`);
//! - a parameter check of an item names the item (`item`, `ops::util::param_check::about_item`)
//!   on every code its check returns (`UNBOUND_PLACEHOLDER` and `NOT_FOUND` of an asset ref
//!   too), and a refusal that depends on this model's specs alone says so (`specOnly`,
//!   `params::spec_only`);
//! - `fin` names each conflict of a `seenRev` write's `CONFLICT` as a line (`lines`,
//!   `commands/fixes.rs` `seen_conflict_then`);
//! - a job's relays add `job`, `asset` and `fix` (`fin-errors` `tests/job_codes.rs`): every
//!   fin-core literal stands in what runs a job, so every type here declares the three.
//!
//! A field is optional where any site leaves it out.

pub mod captions;
pub mod conflict;
pub mod edits;
pub mod ids;
pub mod ops;
pub mod params;
pub mod store;
pub mod time;

/// Declares a details type: `deny_unknown_fields`, camelCase keys, the fields before `?` as
/// written and each after it as an `Option` left out when `None`; implements
/// [`Details`](crate::Details) for `$code`. Used by `fin-errors` for its own types too.
#[macro_export]
#[doc(hidden)]
macro_rules! details_type {
    (
        $(#[$m:meta])*
        $code:literal $name:ident {
            $( $(#[$fm:meta])* $f:ident : $t:ty ),* $(,)?
        }
        $( ? { $( $(#[$om:meta])* $o:ident : $ot:ty ),* $(,)? } )?
    ) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, ::serde::Serialize, ::serde::Deserialize, ::schemars::JsonSchema)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        pub struct $name {
            $( $(#[$fm])* pub $f: $t, )*
            $($(
                $(#[$om])*
                #[serde(default, skip_serializing_if = "Option::is_none")]
                pub $o: Option<$ot>,
            )*)?
        }

        impl $crate::Details for $name {
            const CODE: &'static str = $code;
        }
    };
}

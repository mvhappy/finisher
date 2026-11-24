//! The `finisherd` RPC method names (`@finisher/contracts` `FinRpcs`), the keys `rpc.stats`
//! accepts; re-exported as [`super::names::RPC_METHODS`]. The entries are generated from the RPC
//! group into `names_rpc_gen.rs` (`pnpm regen`; the `REGISTRIES_DRIFT` gate and `finisherd`'s
//! tests keep them equal, #230). A new RPC edits its contract feature module, never this file.

use super::names::NameTable;
use super::names_rpc_gen::RPC_METHOD_NAMES;

const LEN: usize = RPC_METHOD_NAMES.len() + 1;

/// The generated tags, then `"other"` (the value of a method not in the table).
const ENTRIES: [&str; LEN] = {
    let mut all = ["other"; LEN];
    let mut i = 0;
    while i < RPC_METHOD_NAMES.len() {
        all[i] = RPC_METHOD_NAMES[i];
        i += 1;
    }
    all
};

/// `finisherd` RPC methods: every tag of `@finisher/contracts`' `FinRpcs`, from the generated
/// `names_rpc_gen.rs` (a new RPC is added to the contract, never here), plus `"other"`.
pub static RPC_METHODS: NameTable = NameTable::new("RPC_METHODS", &ENTRIES);

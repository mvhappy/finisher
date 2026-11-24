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

/// `finisherd` RPC methods (`@finisher/contracts` `FinRpcs`), plus the `diagnostics.*` RPCs of
/// Task D4, the handshake's `auth.prove` (5A Task 3) and `auth.ticket`, `auth.whoami`,
/// `auth.revokeSelf` (5A Task 6), `console.challenge` (5A Task 7), `server.status`, `server.stop`
/// and `auth.audit.list|purge` (5A Task 8), `auth.credential.mint|list|revoke` (5A Task 9),
/// `auth.credential.rotateMaster` (review of 5A Tasks 8–9, M3), the plugin and registry RPCs
/// (8A Tasks 9a and 9b) and plugin commands (8B Task 9), the `library.*` RPCs (5D), the `jobs.*` RPCs (5C-2), the `agent.*` RPCs (7A Task 2) and the owner's agent settings,
/// `agent.key.*`, `agent.local.*` and `training.closedTargets.*` (7A Task 12),
/// `agent.account.confirm` (7D Task 11), 5B's pairing, device, environment and
/// `settings.write` RPCs, the review RPCs with `history.drop`
/// (5E Task 4), `history.log` (review batch L), 6B-1's `media.cache.status|gc`,
/// `asset.reprobe`, `media.proxy`, `media.proxy.status`, `media.thumbs` and `media.url`, 6C's
/// `media.pcm`, `media.waveform` and `media.listen`, 6D's `media.matte.encode`, 6E's `media.render`
/// and `media.templates`, 6F's `media.previewFrames`, `media.svgVerdict` and `fonts.url`,
/// `agent.hooks.list` (7F Task 2), 8C's model manager `models.list|fetch|watch|rm`,
/// `agent.context` (7G Task 6), `agent.note` (7G Task 7), `media.folder.map`, `asset.hash` and `asset.relink` (arch D40).
pub static RPC_METHODS: NameTable = NameTable::new("RPC_METHODS", &ENTRIES);

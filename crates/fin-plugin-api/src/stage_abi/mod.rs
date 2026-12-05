//! Stage ABI 1, published (arch D48, #315; plugins spec §10.4; plan 8H Task 3): the header
//! ([`header`]), the frozen prelude `stage_abi_1.wgsl` and the bindings the host declares after
//! it ([`prelude`]), `naga` validation of a pack's source ([`validate`]) and the pass, uniform,
//! texture and pad limits ([`passes`]), and the `view` check with its per-window budget
//! ([`view`]). [`check_entry`] runs them all for one manifest entry.
//!
//! Offsets 36 `progress`, 40 `duration` (judge ruling 1) and 44 `sourceTime` (ruling 9) are
//! confirmed; bytes 48…63 stay reserved and zero. Header additions take reserved bytes only;
//! anything more, or a change of meaning, is `stageAbi: 2`.

pub mod header;
mod interface;
pub mod passes;
pub mod prelude;
pub mod texture_png;
pub mod validate;
pub mod view;

pub use header::{HEADER_BYTES, Header, PARAMS_OFFSET, encode_header, offset};
pub use passes::{FileRead, MAX_PASSES, MAX_STAGE_PARAMS, PassDecl};
pub use prelude::{Binding, Bound, PRELUDE, Picture, StageRole, StageShape};
pub use texture_png::PngInfo;
pub use validate::{StageModule, StageProblem, validate_source};

use crate::manifest::media::{EffectBounds, ShaderEntry};

/// The `stageAbi` an entry names for this layout.
pub const STAGE_ABI: u32 = 1;

/// Domain separation for [`seed`]. Its version follows [`STAGE_ABI`] (`v1` is stage ABI 1):
/// any change to the seed function or its inputs is `stageAbi: 2`, and this string moves with
/// it.
const SEED_DOMAIN: &[u8] = b"fin.stage.seed.v1\0";

/// An effect's seed from its effect id (a transition's from its transition id): the first 4
/// little-endian bytes of BLAKE3 over `"fin.stage.seed.v1\0"` and the id. The item id is not an
/// input because `item.split` gives the right half a new item id and keeps effect ids, so both
/// halves get one seed (their renders still differ where `itemTime` restarts). A generator's
/// seed is its stored `seed`, not this. Part of stage ABI 1: any change to this function or its
/// inputs is `stageAbi: 2`, with the domain string's version moving to match.
pub fn seed(id: &str) -> u32 {
    let mut h = blake3::Hasher::new();
    h.update(SEED_DOMAIN);
    h.update(id.as_bytes());
    let b = h.finalize();
    let b = b.as_bytes();
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// Every stage rule for one manifest entry of `role`: its counts (the textures' before any is
/// read), an effect's `bounds`, its static textures (each read with `read`, checked and
/// dropped in turn) and its WGSL `source`. Problems carry JSON pointers below the entry.
pub fn check_entry(
    role: StageRole,
    entry: &dyn ShaderEntry,
    bounds: Option<&EffectBounds>,
    read: &dyn Fn(&str) -> FileRead,
    source: &str,
) -> Result<StageModule, Vec<StageProblem>> {
    let passes: Vec<PassDecl> = entry
        .effective_passes()
        .into_iter()
        .map(|p| PassDecl {
            entry: p.entry,
            size: p.size,
        })
        .collect();
    let mut out = passes::check_counts(passes.len(), entry.params().len());
    out.extend(passes::check_bounds(bounds, entry.params()));
    out.extend(passes::check_texture_count(entry.textures().len()));
    if !out.is_empty() {
        return Err(out);
    }
    let files: Vec<&str> = entry.textures().iter().map(|t| t.file.as_str()).collect();
    out.extend(passes::check_textures(&files, read));
    if !out.is_empty() {
        return Err(out);
    }
    let shape = StageShape {
        role,
        params: entry.params().len(),
        passes: passes.len(),
        textures: files.len(),
        inputs: entry.inputs().len(),
    };
    validate_source(&shape, &passes, source)
}

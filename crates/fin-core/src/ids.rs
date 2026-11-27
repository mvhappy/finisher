//! Entity id allocation. The store allocates durable ids at commit time; `MemIds` is the
//! in-memory allocator for tests, WASM and dry runs.
//!
//! # Id grammar (spec 4 §4.9.1)
//!
//! An id is `<kind prefix><digits>`, optionally followed by `_<tag>`: every id the store
//! mints carries its device's tag (`c12_7kq3`, `br3_7kq3`), so two devices never mint the same
//! id. Bare ids are the genesis entities' (`t1`, `t2`, `tl1`) and `MemIds`' (tests, WASM and
//! the planners' scratch frames); a `MemIds` id never reaches a committed record. A tag is
//! four lower-case Crockford base-32 characters ([`device_tag`], [`is_tag`]). Ids order by
//! (number, tag), bare first ([`id_order`]).

use crate::model::{ItemBody, Project};

/// The kinds of allocated ids, one prefix each (plan 4C Decision 10, owner): items have one
/// kind per item kind. No prefix is another one followed by digits, so an id names at most one
/// kind ([`suffix`]). Font pins are keyed by face, not by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdKind {
    Asset,
    Track,
    /// Clip items.
    Clip,
    Timeline,
    /// Branch ids (`br<n>`, sub-project 4B). The store keeps the counter from 4A on so that
    /// importing another machine's branches raises it too (spec §3.3).
    Branch,
    /// Caption items.
    Caption,
    /// Graphic (Lottie template) items.
    Graphic,
    /// Image items.
    Image,
    /// Adjustment items.
    Adjustment,
    /// Nested-timeline items.
    Nested,
    Marker,
    Transition,
    Bin,
    /// Effects, from one project-wide counter, addressed as `(item, effect)`.
    Effect,
    /// Link groups.
    Link,
    /// Project caption styles.
    Style,
    /// Keyframes, from one project-wide counter, addressed as `(item, path, key)` (spec
    /// §5.12): a split copies keys with their ids.
    Keyframe,
    /// Generator items (schema 9, arch D47).
    Generator,
    /// An item's mask list entries (schema 12, arch D47), from one project-wide counter,
    /// addressed as `(item, mask)`: a split copies entries with their ids.
    Mask,
}

impl IdKind {
    pub const fn prefix(self) -> &'static str {
        match self {
            IdKind::Asset => "a",
            IdKind::Track => "t",
            IdKind::Clip => "c",
            IdKind::Timeline => "tl",
            IdKind::Branch => "br",
            IdKind::Caption => "cap",
            IdKind::Graphic => "g",
            IdKind::Image => "img",
            IdKind::Adjustment => "adj",
            IdKind::Nested => "nst",
            IdKind::Marker => "m",
            IdKind::Transition => "tr",
            IdKind::Bin => "b",
            IdKind::Effect => "fx",
            IdKind::Link => "lk",
            IdKind::Style => "st",
            IdKind::Keyframe => "kf",
            IdKind::Generator => "gen",
            IdKind::Mask => "mk",
        }
    }

    /// The id kind of an item body.
    pub const fn of_item(body: &ItemBody) -> IdKind {
        match body {
            ItemBody::Clip { .. } => IdKind::Clip,
            ItemBody::Caption { .. } => IdKind::Caption,
            ItemBody::Graphic { .. } => IdKind::Graphic,
            ItemBody::Image { .. } => IdKind::Image,
            ItemBody::Adjustment {} => IdKind::Adjustment,
            ItemBody::Nested { .. } => IdKind::Nested,
            ItemBody::Generator { .. } => IdKind::Generator,
        }
    }

    /// Whether ids of this kind name items.
    pub const fn is_item(self) -> bool {
        matches!(
            self,
            IdKind::Clip
                | IdKind::Caption
                | IdKind::Graphic
                | IdKind::Image
                | IdKind::Adjustment
                | IdKind::Nested
                | IdKind::Generator
        )
    }

    const fn slot(self) -> usize {
        self as usize
    }
}

pub trait IdAlloc {
    fn next(&mut self, kind: IdKind) -> String;
}

/// Every kind, in declaration order.
pub const ID_KINDS: [IdKind; 19] = [
    IdKind::Asset,
    IdKind::Track,
    IdKind::Clip,
    IdKind::Timeline,
    IdKind::Branch,
    IdKind::Caption,
    IdKind::Graphic,
    IdKind::Image,
    IdKind::Adjustment,
    IdKind::Nested,
    IdKind::Marker,
    IdKind::Transition,
    IdKind::Bin,
    IdKind::Effect,
    IdKind::Link,
    IdKind::Style,
    IdKind::Keyframe,
    IdKind::Generator,
    IdKind::Mask,
];

/// In-memory counters, one per kind; the next id is one past the last allocated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemIds {
    next: [u64; ID_KINDS.len()],
}

impl Default for MemIds {
    fn default() -> Self {
        MemIds {
            next: [1; ID_KINDS.len()],
        }
    }
}

/// Crockford base-32 in lower case: no `i`, `l`, `o` or `u`.
const CROCKFORD: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// Whether `s` is a device tag: four lower-case Crockford base-32 characters.
pub fn is_tag(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|b| CROCKFORD.contains(&b))
}

/// The tag of namespace `n` of server `server_id` in project `project_id` (spec 4 §4.9.1):
/// the first four Crockford base-32 characters (20 bits) of
/// `blake3("fin-device\0" ‖ projectId ‖ "\0" ‖ serverId ‖ "\0" ‖ n)`, `n` in decimal.
/// Derived, so it needs no coordination; per project, so it links no device across projects.
pub fn device_tag(project_id: &str, server_id: &str, n: u32) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"fin-device\0");
    h.update(project_id.as_bytes());
    h.update(b"\0");
    h.update(server_id.as_bytes());
    h.update(b"\0");
    h.update(n.to_string().as_bytes());
    let b = h.finalize();
    let b = b.as_bytes();
    let bits = (u32::from(b[0]) << 12) | (u32::from(b[1]) << 4) | (u32::from(b[2]) >> 4);
    (0..4)
        .map(|i| char::from(CROCKFORD[((bits >> (15 - 5 * i)) & 31) as usize]))
        .collect()
}

/// `(number, tag)` of `id` when it is `prefix`, digits and optionally `_<tag>`.
pub fn parse_id<'a>(id: &'a str, prefix: &str) -> Option<(u64, Option<&'a str>)> {
    let rest = id.strip_prefix(prefix)?;
    let (digits, tag) = match rest.split_once('_') {
        Some((d, t)) => (d, Some(t)),
        None => (rest, None),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if tag.is_some_and(|t| !is_tag(t)) {
        return None;
    }
    Some((digits.parse().ok()?, tag))
}

/// The tag of `id` (`c12_7kq3` → `7kq3`), whatever its kind; `None` for a bare id.
pub fn tag_of(id: &str) -> Option<&str> {
    let (head, tag) = id.rsplit_once('_')?;
    (is_tag(tag) && head.ends_with(|c: char| c.is_ascii_digit())).then_some(tag)
}

/// Numeric suffix of `id` when it is `prefix` followed by digits, tagged or not.
pub(crate) fn suffix(id: &str, prefix: &str) -> Option<u64> {
    parse_id(id, prefix).map(|(n, _)| n)
}

/// `(prefix, number, tag)` of an id of any kind.
fn split_any(id: &str) -> Option<(&str, u64, Option<&str>)> {
    let start = id.find(|c: char| c.is_ascii_digit())?;
    let prefix = &id[..start];
    let (n, tag) = parse_id(id, prefix)?;
    Some((prefix, n, tag))
}

/// The order of ids: by prefix, then (number, tag) with the bare id first; anything that is
/// no id after every id, by text.
pub fn id_order(a: &str, b: &str) -> std::cmp::Ordering {
    match (split_any(a), split_any(b)) {
        (Some(x), Some(y)) => x.cmp(&y).then_with(|| a.cmp(b)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

/// Up to five ids of `ids` with the prefix and number of `id` under another tag, or bare
/// (the `NOT_FOUND` hint `details.didYouMean`, spec 4 §4.9.1), in [`id_order`].
pub fn did_you_mean<'a>(id: &str, ids: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let Some((prefix, n, _)) = split_any(id) else {
        return Vec::new();
    };
    let mut out: Vec<&str> = ids
        .into_iter()
        .filter(|c| *c != id && split_any(c).is_some_and(|(p, m, _)| p == prefix && m == n))
        .collect();
    out.sort_by(|a, b| id_order(a, b));
    out.dedup();
    out.truncate(5);
    out.into_iter().map(String::from).collect()
}

impl MemIds {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeds each counter past the highest numeric suffix present in `project`, over every
    /// id it holds ([`Project::entity_ids`]). Each id raises the one kind whose prefix it
    /// carries, whichever entity holds it, so an id is never handed out twice. A `Project`
    /// holds no branch ids, so the branch counter starts at 1.
    pub fn after(project: &Project) -> Self {
        let mut ids = MemIds::new();
        let mut seen = |id: &str| {
            for kind in ID_KINDS {
                if let Some(n) = suffix(id, kind.prefix()) {
                    let slot = &mut ids.next[kind.slot()];
                    *slot = (*slot).max(n.saturating_add(1));
                }
            }
        };
        for id in project.entity_ids() {
            seen(id);
        }
        ids
    }
}

impl IdAlloc for MemIds {
    fn next(&mut self, kind: IdKind) -> String {
        let n = &mut self.next[kind.slot()];
        let id = format!("{}{}", kind.prefix(), n);
        *n += 1;
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_ids_use_br_and_do_not_collide_with_other_prefixes() {
        let mut ids = MemIds::new();
        assert_eq!(ids.next(IdKind::Branch), "br1");
        assert_eq!(ids.next(IdKind::Branch), "br2");
        // Each kind's ids are only its own: `br1` is no other kind's, `tl1` is not a track's.
        for kind in ID_KINDS {
            let own = format!("{}7", kind.prefix());
            for other in ID_KINDS {
                assert_eq!(
                    suffix(&own, other.prefix()).is_some(),
                    kind == other,
                    "{own}"
                );
            }
        }
    }
}

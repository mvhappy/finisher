//! The mask list's part of [`super::range::references`] (arch D47, #314): what an export
//! preflight needs to refuse up front what the compositor would leave out mid-job.
//!
//! - Each item's enabled list entries ([`RangeMask`]), in list order (the plan's
//!   `MaskLayerPlan`s), with the matte asset or track each reads: a preflight names an entry
//!   whose matte is unavailable, and a list past [`MAX_MASKS`] entries (`MEDIA_LIMIT {limit:
//!   masks}`).
//! - Each track a folded list reads ([`RangeMatte`]): the reader, the entry, the track and the
//!   items that track holds over the reader's part of the range (a hidden track's or a drawn
//!   one's), so a layer a matte track holds that an export cannot draw is reported on each
//!   layer reading it, and through nested matte tracks. A list past [`MAX_MASKS`] entries is
//!   not folded, so it reads no track (the compositor makes no composite of it); neither does a
//!   layer only such a list's track holds.
//! - The most track matte composites one instant of the range makes (`composites`), modelled on
//!   the compositor's count of a frame's (`fin-compositor` `matte_track`): one a track a timeline
//!   instance reads (two readers of one instance share it; a nested item's timeline is an
//!   instance of its own), the tracks a matte track's layers read too. It is counted over time
//!   spans, not frames (the walk knows no frame rate), so an overlap shorter than a frame
//!   counts as well: an upper bound. It equals the compositor's count except for a nested item
//!   drawn inside a composite: the compositor gives a nested group a new instance each time it
//!   is entered (`source/enter.rs`), so a nested item on a drawn track that is also read as a
//!   matte is entered twice (as a layer and inside the composite) and the compositor counts its
//!   own track mattes twice, this walk once. Exports do not draw nested items yet
//!   (`EXPORT_UNDRAWN_KINDS`), so no verdict differs today.

use std::collections::HashMap;
use std::rc::Rc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::range::Walk;
use super::transition::{TrackIndex, extent};
use crate::error::CoreError;
use crate::model::{Timeline, TrackKind};
use crate::time::Rational;

/// The most entries a mask list the compositor folds (`fin-compositor` `mask_combine`); past it
/// the list is left out with `MEDIA_LIMIT {limit: masks}`.
pub const MAX_MASKS: usize = 16;

/// One enabled entry of an item's mask list: its id, and the `matte` asset or the `track` it
/// reads (neither for a shape, or a kind this build does not know).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RangeMask {
    pub mask: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
}

/// A track a folded mask list reads: the reading `item`, its entry (`mask`), the `track`, and
/// the items that track holds over the reader's part of the range, once each, in the order met.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RangeMatte {
    pub item: String,
    pub mask: String,
    pub track: String,
    pub items: Vec<String>,
}

/// A composite's instance (the nested items walked into, outermost first) and track.
pub(crate) type CompositeKey<'a> = (Vec<&'a str>, &'a str);

/// A track an item's track mask reads, over that item's part of the range: the reader and its
/// entry, and whether the composite is made (`live`: the reader's list is folded and the reader
/// drawn, on a drawn track or in a composite that is made).
#[derive(Clone, Copy)]
pub(super) struct Read<'a> {
    pub(super) track: &'a str,
    pub(super) a: Rational,
    pub(super) b: Rational,
    pub(super) reader: &'a str,
    pub(super) mask: &'a str,
    pub(super) live: bool,
}

impl<'a> Walk<'a> {
    /// The items track `read.track` of `tl` holds under its reader: a hidden one's walked (the
    /// tracks they read added to `reads`), a drawn one's (walked already) listed. `None` for a
    /// track the graph rules out (missing, not video): no composite.
    fn read_items(
        &mut self,
        tl: &'a Timeline,
        read: Read<'a>,
        nested: bool,
        reads: &mut Vec<Read<'a>>,
    ) -> Result<Option<Vec<&'a str>>, CoreError> {
        let Some(track) = tl
            .tracks
            .iter()
            .find(|t| t.id == read.track && t.kind == TrackKind::Video)
        else {
            return Ok(None);
        };
        let mut met = Vec::new();
        if !track.mute {
            let drawn = self.tracks(tl)?;
            if let Some(index) = drawn.iter().find(|i| i.track.id == track.id) {
                for i in index.candidates(read.a, read.b, false) {
                    let (into, out) = index.roles(i);
                    let (start, end) = extent(&track.items[i], into, out)?;
                    if start.max(read.a) < end.min(read.b) {
                        met.push(track.items[i].id.as_str());
                    }
                }
            }
            return Ok(Some(met));
        }
        let index = match self.mattes.get(&(tl.id.as_str(), track.id.as_str())) {
            Some(i) => Rc::clone(i),
            None => {
                let built = Rc::new(TrackIndex::new(track)?);
                self.mattes.insert((&tl.id, &track.id), Rc::clone(&built));
                built
            }
        };
        let (a, b, live) = (read.a, read.b, read.live);
        self.track_range(&index, tl, a, b, nested, live, reads, Some(&mut met))?;
        Ok(Some(met))
    }

    /// The video tracks of `tl` that `reads` names, each over its reader's part of the range,
    /// and those their items read in turn: a hidden one walked, a drawn one (walked already)
    /// listed; a track the graph rules out (missing, not video) reads nothing. A made
    /// composite's read is recorded with its items (`refs.mattes`) and its span. A read met
    /// again is not walked again, so even a cycle (refused by the ops) ends.
    pub(super) fn mattes(
        &mut self,
        tl: &'a Timeline,
        nested: bool,
        mut reads: Vec<Read<'a>>,
    ) -> Result<(), CoreError> {
        let mut done: HashMap<(&'a str, Rational, Rational, bool), Option<Vec<&'a str>>> =
            HashMap::new();
        while let Some(read) = reads.pop() {
            let key = (read.track, read.a, read.b, read.live);
            let items = match done.get(&key) {
                Some(items) => items.clone(),
                None => {
                    let items = self.read_items(tl, read, nested, &mut reads)?;
                    done.insert(key, items.clone());
                    items
                }
            };
            let Some(items) = items.filter(|_| read.live) else {
                continue;
            };
            record_read(
                &mut self.refs.mattes,
                read.reader,
                read.mask,
                read.track,
                &items,
            );
            let span = (
                read.a.checked_add(self.offset)?,
                read.b.checked_add(self.offset)?,
            );
            self.spans
                .push(((self.path.clone(), read.track), span.0, span.1));
        }
        Ok(())
    }
}

/// Adds `items` to the read of `track` by `item`'s entry `mask` (made on first sight).
fn record_read(out: &mut Vec<RangeMatte>, item: &str, mask: &str, track: &str, items: &[&str]) {
    let at = match out
        .iter()
        .position(|m| m.item == item && m.mask == mask && m.track == track)
    {
        Some(at) => at,
        None => {
            out.push(RangeMatte {
                item: item.to_string(),
                mask: mask.to_string(),
                track: track.to_string(),
                items: Vec::new(),
            });
            out.len() - 1
        }
    };
    let row = &mut out[at];
    for i in items {
        if !row.items.iter().any(|x| x == i) {
            row.items.push((*i).to_string());
        }
    }
}

/// The most distinct keys whose `[from, to)` spans cover one instant.
pub(crate) fn peak(spans: &[(CompositeKey<'_>, Rational, Rational)]) -> u32 {
    // Ends before starts at one time: the spans are half-open.
    let mut events: Vec<(Rational, bool, usize)> = spans
        .iter()
        .enumerate()
        .filter(|(_, (_, a, b))| a < b)
        .flat_map(|(i, (_, a, b))| [(*a, true, i), (*b, false, i)])
        .collect();
    events.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.cmp(&y.1)));
    let mut open: HashMap<&CompositeKey<'_>, u32> = HashMap::new();
    let (mut now, mut most) = (0u32, 0u32);
    for (_, start, i) in events {
        let n = open.entry(&spans[i].0).or_default();
        if start {
            *n += 1;
            if *n == 1 {
                now += 1;
                most = most.max(now);
            }
        } else {
            *n -= 1;
            if *n == 0 {
                now -= 1;
            }
        }
    }
    most
}

pub(crate) fn is_zero(n: &u32) -> bool {
    *n == 0
}

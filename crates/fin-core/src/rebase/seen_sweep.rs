//! The range a trim, slide or caption merge sweeps, read by position where its item does not
//! lie (`seen_judge`, D41, #789). The neighbour read (`seen_reads::around`) meets what the
//! edit meets only in a state where the item lies where the edit is made. Below the record
//! of ours' author that made the item, or that moved it there from another track or from
//! elsewhere on its own, it reads nothing there, or the item's neighbours at its old place;
//! yet in her frame the item lies at that place and the edit meets what lies at its edges.
//!
//! So each item whose neighbours an op reads also names a position: its extent before and
//! after the op, joined ([`sweeps`]), in the op's own frame. It is read as a neighbour read by
//! position ([`read`]): what the span covers, as an overwrite's (`seen_reads::At::covered`),
//! and what abuts it, the item ending at its start and the one starting at its end, whose
//! edges a slide or roll moves along. Its start is read back to the seen frame with
//! `Assoc::Before` and its end with `Assoc::After` ([`assoc`]), through ours' earlier ops and
//! her records alike: across a range she closed at an edge, what abuts it is her neighbour
//! there, not what she removed (which the span then covers, the safe side). It is compared
//! only where the item does not overlap the span on its track on either side of a record
//! ([`lies`], [`Reads::mask`]): where it does, the neighbour read is the one that holds (a
//! change to the far edge of a neighbour the read meets refuses nothing, #753).

use crate::apply::{Applier, ApplyEnv, ApplyMode};
use crate::error::CoreError;
use crate::ids::MemIds;
use crate::model::Project;
use crate::ops::util::find_item;
use crate::time::Rational;
use crate::tx::Tx;

use super::map::Assoc;
use super::seen_reads::{At, Plan, Reads, at, track};

/// The range an op's edit sweeps for one item whose neighbours it reads, in the op's frame:
/// the item, its track and the span `[from, to)`.
pub(super) type Sweep = (String, String, Rational, Rational);

/// Per op of `tx` (applied in `mode` from `base`), the [`Sweep`] of each item its plan reads
/// the neighbours of (`plans`): the item's extent before the op joined with its extent after
/// it (before only, where the op removes it), on the track it is on before the op. The ops
/// are replayed only when one reads neighbours.
pub(super) fn sweeps(
    base: &Project,
    tx: &Tx,
    mode: ApplyMode,
    plans: &[Plan],
) -> Result<Vec<Vec<Sweep>>, CoreError> {
    let mut out = vec![Vec::new(); tx.ops.len()];
    let Some(last) = plans.iter().rposition(|p| !p.neighbours.is_empty()) else {
        return Ok(out);
    };
    let mut run = Applier::new(base, tx.schema_version, mode, ApplyEnv::default())?;
    run.reserve(&tx.ops);
    let ids = &mut MemIds::after(base);
    for (k, op) in tx.ops[..=last].iter().enumerate() {
        let items = &plans[k].neighbours;
        let before: Vec<_> = items.iter().map(|x| extent(run.project(), x)).collect();
        run.op(k, op, ids)?;
        for (x, b) in items.iter().zip(before) {
            let Some((t, from, to)) = b else {
                continue;
            };
            let (from, to) = match extent(run.project(), x) {
                Some((u, f, e)) if u == t => (from.min(f), to.max(e)),
                _ => (from, to),
            };
            out[k].push((x.clone(), t, from, to));
        }
    }
    Ok(out)
}

/// Item `id`'s track and extent in `project`.
fn extent(project: &Project, id: &str) -> Option<(String, Rational, Rational)> {
    let (at, i) = find_item(project, id)?;
    let t = at.get(project);
    let item = &t.items[i];
    Some((t.id.clone(), item.start, item.end().ok()?))
}

/// How position `i` of `plan` and its span's end are read back: a swept range's outwards
/// (`Before`, `After`), any other as a position and an overwrite's end (`After`, `Before`).
pub(super) fn assoc(plan: &Plan, i: usize) -> (Assoc, Assoc) {
    match plan.sweep.get(i).is_some_and(Option::is_some) {
        true => (Assoc::Before, Assoc::After),
        false => (Assoc::After, Assoc::Before),
    }
}

/// What swept range `[p, to)` of `item` on `track_id` reads in `project`: nothing but that
/// the item lies there ([`lies`]), or what a position with that span reads and the item
/// starting at its end.
pub(super) fn read(project: &Project, item: &str, track_id: &str, p: Rational, to: Rational) -> At {
    if lies(project, item, track_id, p, to) {
        return At {
            lies: true,
            ..At::default()
        };
    }
    let next = track(project, track_id)
        .and_then(|t| t.items.iter().find(|i| i.start == to))
        .map(|i| i.id.clone());
    At {
        next,
        ..at(project, track_id, p, Some(to))
    }
}

/// Whether item `id` lies on `track_id` in `project`, overlapping `[from, to)`: there the
/// neighbour read meets what the edit meets.
fn lies(project: &Project, id: &str, track_id: &str, from: Rational, to: Rational) -> bool {
    track(project, track_id).is_some_and(|t| {
        t.items
            .iter()
            .find(|i| i.id == id)
            .and_then(|i| Some((i.start, i.end().ok()?)))
            .is_some_and(|(s, e)| s < to && from < e)
    })
}

impl Reads {
    /// `b` and `a`, `plan` read before and after a record: a swept span ([`sweeps`],
    /// `Plan::sweep`) read where its item lies there on either side is compared on neither.
    pub fn mask(plan: &Plan, b: &Reads, a: &mut Reads) {
        let n = a.positions.len().min(b.positions.len());
        for (i, item) in plan.sweep.iter().enumerate().take(n) {
            if item.is_some() && (b.positions[i].lies || a.positions[i].lies) {
                a.positions[i] = b.positions[i].clone();
            }
        }
    }
}

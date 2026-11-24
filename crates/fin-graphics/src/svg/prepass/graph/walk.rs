//! The depth-first walk over the reference graph (see `graph.rs`): iterative, so no input
//! exhausts the stack.

use super::super::super::faces::{
    MAX_TEXT_MEMORY, TEXT_CHAR_BYTES, TEXT_CHUNK_BYTES, TEXT_POINT_BYTES,
};
use super::super::{MAX_DRAWN_ELEMENTS, MAX_ELEMENTS};
use super::{
    BOTTOM, Edge, MARK_END, MARK_MID, MARK_START, MAX_NESTING, MAX_TEXT_CHARS, Own, REFERENCE_COST,
    TEXT, TREE, text,
};

/// The depth-first walk over `edges` from `root`: cycles, expansion, depth and text per node,
/// and the totals at the root. Nodes from `elements` on stand for inherited paint (no element
/// of their own).
pub(super) fn walk(
    root: usize,
    edges: &[Vec<Edge>],
    own: &[Own],
    elements: usize,
) -> Result<Own, String> {
    let n = edges.len();
    let mut mark = vec![0u8; n];
    // Elements drawn (every reference counts its target again) and elements in usvg's tree
    // (children and `<use>` copies only: paint servers, masks and the like are converted once).
    let (mut cost, mut tree, mut depth) = (vec![0u64; n], vec![0u64; n], vec![0u64; n]);
    let mut sum = vec![Own::default(); n];
    let mut stack = vec![(root, false)];
    while let Some((i, exit)) = stack.pop() {
        if exit {
            let real = u64::from(i < elements);
            let (mut total, mut copies, mut base, mut s) = (real, real, real, own[i]);
            // The shapes below first: a marker set here is laid out once per placement on them.
            for e in edges[i].iter().filter(|e| e.flags & TREE != 0) {
                s.shapes = s.shapes.saturating_add(sum[e.to as usize].shapes);
                s.mids = s.mids.saturating_add(sum[e.to as usize].mids);
            }
            for e in &edges[i] {
                let (t, hop) = (e.to as usize, u64::from(e.hop));
                total = total.saturating_add(cost[t]);
                if e.flags & TREE != 0 {
                    copies = copies.saturating_add(tree[t]);
                }
                if e.flags & BOTTOM == 0 {
                    base = base.max(depth[t].saturating_add(hop));
                }
                if e.flags & TEXT != 0 {
                    let times = placements(e.flags, &s);
                    let add = |n: u64, m: u64| n.saturating_add(m.saturating_mul(times));
                    s.chars = add(s.chars, sum[t].chars);
                    s.shaping = add(s.shaping, sum[t].shaping);
                    s.memory = add(s.memory, sum[t].memory);
                }
                if e.flags & TREE != 0 {
                    s.style = s.style.saturating_add(sum[t].style);
                    s.copy = s.copy.saturating_add(sum[t].copy);
                    s.trefs = s.trefs.saturating_add(sum[t].trefs);
                }
            }
            // A paint is used at the bottom of what holds it.
            let mut deepest = base;
            for e in edges[i].iter().filter(|e| e.flags & BOTTOM != 0) {
                let at = base.saturating_sub(1).saturating_add(u64::from(e.hop));
                deepest = deepest.max(at.saturating_add(depth[e.to as usize]));
            }
            if copies > MAX_ELEMENTS {
                return Err(format!(
                    "the SVG expands to more than {MAX_ELEMENTS} elements (children and <use> \
                     copies)"
                ));
            }
            if total > MAX_DRAWN_ELEMENTS {
                return Err(format!(
                    "the SVG expands to more than {MAX_DRAWN_ELEMENTS} elements through references"
                ));
            }
            if deepest > MAX_NESTING {
                return Err(format!(
                    "elements and references nest deeper than {MAX_NESTING} (an element counts \
                     1, a reference {REFERENCE_COST})"
                ));
            }
            if s.chars > MAX_TEXT_CHARS {
                return Err(format!(
                    "the SVG lays out more than {} characters of text (weighted: an element in \
                     a text counts {} more, a positioned character {} more)",
                    MAX_TEXT_CHARS,
                    text::TEXT_SPAN_WEIGHT,
                    text::POSITIONED_CHAR_WEIGHT
                ));
            }
            if s.shaping > text::MAX_TEXT_SHAPING {
                return Err(format!(
                    "the SVG's text takes more than {} steps to shape (a text chunk's characters \
                     times its spans)",
                    text::MAX_TEXT_SHAPING
                ));
            }
            if s.memory > MAX_TEXT_MEMORY {
                return Err(format!(
                    "the SVG's text needs more than {} MiB to lay out with the pinned faces (a \
                     character {} B or {} B an outline point of its glyph, a text chunk or span {} B \
                     more)",
                    MAX_TEXT_MEMORY >> 20,
                    TEXT_CHAR_BYTES,
                    TEXT_POINT_BYTES,
                    TEXT_CHUNK_BYTES
                ));
            }
            (cost[i], tree[i], depth[i], sum[i], mark[i]) = (total, copies, deepest, s, 2);
            continue;
        }
        if mark[i] != 0 {
            continue;
        }
        mark[i] = 1;
        stack.push((i, true));
        for e in &edges[i] {
            match mark[e.to as usize] {
                1 => return Err("references form a cycle".into()),
                2 => {}
                _ => stack.push((e.to as usize, false)),
            }
        }
    }
    Ok(sum[root])
}

/// How many times an edge's target text is laid out: once, or for a marker edge once per
/// placement on the shapes `at` its source holds (start and end once a shape, mid `mids`).
fn placements(flags: u8, at: &Own) -> u64 {
    if flags & (MARK_START | MARK_MID | MARK_END) == 0 {
        return 1;
    }
    let ends = u64::from(flags & MARK_START != 0) + u64::from(flags & MARK_END != 0);
    let mid = if flags & MARK_MID != 0 { at.mids } else { 0 };
    ends.saturating_mul(at.shapes).saturating_add(mid)
}

/// The nodes a `marker-mid` may be drawn on: each node with a `marker-mid` edge and what it
/// holds (children and `<use>` copies, transitively), the shapes whose mid placements the walk
/// multiplies a marker's text by (#130 re-review, R1), of those usvg draws ([`shown`]: an unused
/// definition is neither charged nor read; #584).
pub(super) fn under_mid(edges: &[Vec<Edge>], shown: &[bool]) -> Vec<bool> {
    let mut seen: Vec<bool> = edges
        .iter()
        .map(|out| out.iter().any(|e| e.flags & MARK_MID != 0))
        .collect();
    let mut stack: Vec<usize> = (0..edges.len()).filter(|&i| seen[i]).collect();
    while let Some(i) = stack.pop() {
        for e in edges[i].iter().filter(|e| e.flags & TREE != 0) {
            if !seen[e.to as usize] {
                seen[e.to as usize] = true;
                stack.push(e.to as usize);
            }
        }
    }
    for (s, shown) in seen.iter_mut().zip(shown) {
        *s &= *shown;
    }
    seen
}

/// The nodes usvg may draw (#584): from `root` along tree edges (children and `<use>` copies)
/// into the elements it converts in place (`drawn`: graphic elements, groups, `a`, `switch`,
/// `svg`; usvg's `convert_element`), and from each referenced element (`target`: a `<use>`'s,
/// a mask's, a pattern's or a marker's content, drawn where it is referenced, inheriting from
/// where it is written). What a `<defs>`, a `<symbol>`, an unused mask or the like holds is
/// not, unless referenced.
pub(super) fn shown(
    edges: &[Vec<Edge>],
    root: usize,
    drawn: &[bool],
    target: &[bool],
) -> Vec<bool> {
    let mut shown = target.to_vec();
    shown[root] = true;
    let mut stack: Vec<usize> = (0..edges.len()).filter(|&i| shown[i]).collect();
    while let Some(i) = stack.pop() {
        for e in edges[i].iter().filter(|e| e.flags & TREE != 0) {
            let t = e.to as usize;
            if !shown[t] && drawn[t] {
                shown[t] = true;
                stack.push(t);
            }
        }
    }
    shown
}

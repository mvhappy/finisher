//! The depth-first walk over the reference graph (see `graph.rs`): iterative, so no input
//! exhausts the stack.

use super::super::super::faces::{
    MAX_TEXT_MEMORY, TEXT_CHAR_BYTES, TEXT_CHUNK_BYTES, TEXT_POINT_BYTES,
};
use super::super::{MAX_DRAWN_ELEMENTS, MAX_ELEMENTS};
use super::{BOTTOM, Edge, MAX_NESTING, MAX_TEXT_CHARS, Own, REFERENCE_COST, TEXT, TREE, text};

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
                    s.chars = s.chars.saturating_add(sum[t].chars);
                    s.shaping = s.shaping.saturating_add(sum[t].shaping);
                    s.memory = s.memory.saturating_add(sum[t].memory);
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

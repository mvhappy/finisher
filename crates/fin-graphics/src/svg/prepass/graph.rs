//! The SVG sanitiser's reference graph (6D Decision 13; Task 14 reviews B1, B1a–c, N1–N4,
//! S1–S2): every edge usvg's recursive conversion and resvg's render can follow,
//! over-approximated, so cycles, expansion, nesting, text and style-sheet cost are bounded
//! before usvg sees the document.
//!
//! The edges are an element's children and its references:
//! - `href` (any namespace; not an `<a>`'s link) and every `url(#…)` in its attributes, its
//!   `style` included, which covers `<use>`, `feImage`, `textPath`, `tref` and the `href`
//!   templates of gradients, patterns and filters;
//! - every `url(#…)` of a `<style>` rule whose selector matches it (`svg_css.rs`);
//! - **inherited paint** (N1): usvg takes an unpainted shape's `fill`, `stroke` and markers from
//!   its nearest ancestor that sets them, which for a pattern's, mask's, marker's or `feImage`
//!   target's content can be outside it. So every referenced element (but gradients, filters
//!   and text-only targets, whose content paints nothing) has an edge to the paint its nearest
//!   ancestor sets for each of those five properties (by attribute, `style` or a matched rule;
//!   through `inherit` to the next). A paint is used at the bottom of the element that sets or
//!   inherits it, so its hop starts at that element's own depth below;
//! - an id names **every** element that carries it (an `id` with any prefix), compared without the
//!   white space around it (N2: svgtypes ends an IRI at a space only, so `#p&#9;` names `p\t`):
//!   usvg's `<use>` takes the first and its `links` the last, so all are edges.
//!
//! On that graph (iterative, so no input exhausts the stack) `SVG_UNSAFE` refuses:
//! - a cycle (usvg breaks only some 1- and 2-cycles);
//! - an expansion past [`MAX_ELEMENTS`](super::MAX_ELEMENTS) elements;
//! - a weighted depth past [`MAX_NESTING`] (an element counts 1, a reference
//!   [`REFERENCE_COST`]);
//! - text past [`MAX_TEXT_CHARS`] weighted characters (a marker's counted once per place usvg
//!   draws it: `marks.rs`) ([`TEXT_SPAN_WEIGHT`](super::text::TEXT_SPAN_WEIGHT),
//!   [`POSITIONED_CHAR_WEIGHT`](super::text::POSITIONED_CHAR_WEIGHT)) or [`MAX_TEXT_SHAPING`](super::text::MAX_TEXT_SHAPING) shaping steps, a `tref` counting all
//!   the text of its target, and `tref` lookups past [`MAX_TREF_SCAN`] (`svg_text.rs`);
//! - a selector past [`MAX_SELECTOR_COMBINATORS`](super::css::MAX_SELECTOR_COMBINATORS) combinators, and style sheets past
//!   [`MAX_STYLE_MATCHES`] selector-matching steps, over the document before any rule is
//!   matched and over the `<use>`-expanded tree after (`svg_css.rs`).

use std::collections::HashMap;

use super::css::{self, Shape, XmlNode};

mod inherit;
mod walk;
use super::text::{self, MAX_TREF_SCAN, TEXT_ELEMENTS};
use super::{MAX_NESTING, REFERENCE_COST, SVG_NS, local_urls};

pub use super::css::{MAX_STYLE_COPY_BYTES, MAX_STYLE_MATCHES};
pub use super::text::MAX_TEXT_CHARS;

/// The most reference edges (and inherited-paint ids) the graph builds: past it the SVG is
/// refused as the edges are made, before they take memory (Task 14 review of 34c18953: 20,000
/// elements sharing an id × 20,000 `<use>`s made 400M edges, one rule with 10,000 `url(#a)`
/// matched on 10,000 elements 100M). Children are not counted (at most `NODES_LIMIT`).
pub const MAX_REFERENCE_EDGES: u64 = 1_000_000;
/// Bytes of an attribute value one selector-matching step reads (a longer `class` or attribute
/// value counts a step per this many bytes: simplecss's `~=` splits the whole value).
const VALUE_STEP: u64 = 64;

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
/// The namespaces usvg reads presentation attributes in.
const ATTRIBUTE_NS: [&str; 4] = [
    "http://www.w3.org/2000/svg",
    "http://www.w3.org/1999/xlink",
    XML_NS,
    "",
];
/// The inherited properties whose value may be a paint server or marker.
const PAINT: [&str; 5] = ["fill", "stroke", "marker-start", "marker-mid", "marker-end"];
/// Referenced elements whose content never paints: no inherited-paint edges.
const UNPAINTED: [&str; 7] = [
    "linearGradient",
    "radialGradient",
    "stop",
    "filter",
    "title",
    "desc",
    "metadata",
];
const NONE: u32 = u32::MAX;

/// The properties a declaration of `name` sets, as bits of [`PAINT`].
fn paint_bits(name: &str) -> u8 {
    match name {
        "marker" => 0b11100,
        n => PAINT.iter().position(|p| *p == n).map_or(0, |i| 1 << i),
    }
}

/// The ids a reference `r` (after its `#`) may name: trimmed, and up to its first space.
fn keys(r: &str) -> [&str; 2] {
    let first = r.trim_start().split(' ').next().unwrap_or("").trim();
    [r.trim(), first]
}

/// The edge applies at the bottom of its source (a paint the content below uses).
const BOTTOM: u8 = 1;
/// The edge is in usvg's parsed tree (a child, a `<use>`), which style rules are matched on.
const TREE: u8 = 2;
/// The edge carries its target's laid-out text (not a `tref`'s, counted as its own).
const TEXT: u8 = 4;
/// The edge is a `marker-start`, `marker-mid` or `marker-end`: its target's text is laid out
/// once per placement of that marker on the shapes at and below its source (`marks.rs`).
const MARK_START: u8 = 8;
const MARK_MID: u8 = 16;
const MARK_END: u8 = 32;

/// The marker flags of [`PAINT`] bits (`marker-start`, `-mid`, `-end` are bits 2 to 4).
fn mark_flags(bits: u8) -> u8 {
    ((bits >> 2) & 0b111) << 3
}

#[derive(Clone, Copy)]
struct Edge {
    to: u32,
    hop: u32,
    flags: u8,
}

/// What each node costs on its own, summed along the edges by [`walk`].
#[derive(Clone, Copy, Default)]
struct Own {
    chars: u64,
    shaping: u64,
    /// Bytes laying the text out takes with the faces (`faces.rs`; 0 without faces).
    memory: u64,
    style: u64,
    trefs: u64,
    /// Bytes usvg copies into the element: matched rules' and its `style`'s declarations.
    copy: u64,
    /// The shapes at and below it (children and `<use>` copies), and their `marker-mid`
    /// placements (`marks.rs`): what a marker set here is drawn per.
    shapes: u64,
    mids: u64,
}

struct Graph<'a> {
    ids: HashMap<&'a str, Vec<usize>>,
    edges: Vec<Vec<Edge>>,
    own: Vec<Own>,
    target: Vec<bool>,
    /// Per element: [`PAINT`] properties set (low byte) and set to `inherit` (high byte).
    sets: Vec<u16>,
    /// The `url(#…)` ids each (element, [`PAINT`] index) sets.
    paint: HashMap<(usize, u8), Vec<&'a str>>,
    /// Reference edges and paint ids made so far ([`MAX_REFERENCE_EDGES`]).
    made: u64,
}

impl<'a> Graph<'a> {
    /// Whether [`MAX_REFERENCE_EDGES`] is passed: nothing more is built.
    fn full(&self) -> bool {
        self.made > MAX_REFERENCE_EDGES
    }

    /// Edges from `from` to every element `id` may name.
    fn refer(&mut self, from: usize, id: &str, hop: u64, flags: u8) {
        let [a, b] = keys(id);
        let n = self.ids.get(a).map_or(0, Vec::len)
            + if b != a {
                self.ids.get(b).map_or(0, Vec::len)
            } else {
                0
            };
        self.made = self.made.saturating_add(n as u64);
        if self.full() {
            return;
        }
        let mut targets: Vec<usize> = self.ids.get(a).cloned().unwrap_or_default();
        if b != a {
            targets.extend(self.ids.get(b).into_iter().flatten());
        }
        for t in targets {
            self.target[t] = true;
            self.edges[from].push(Edge {
                to: t as u32,
                hop: hop as u32,
                flags,
            });
        }
    }

    /// A declaration `name: value` on element `e` (an attribute, a `style` entry or a rule's).
    fn declare(&mut self, e: usize, name: &str, value: &'a str, sets: bool) {
        if self.full() {
            return;
        }
        let bits = paint_bits(name);
        let urls = local_urls(value);
        if bits != 0 && sets {
            self.made = self.made.saturating_add(urls.len() as u64);
            if self.full() {
                return;
            }
            let inherit = value.trim().eq_ignore_ascii_case("inherit");
            self.sets[e] |= u16::from(bits) | if inherit { u16::from(bits) << 8 } else { 0 };
            for p in (0..5u8).filter(|p| bits & (1 << p) != 0) {
                self.paint.entry((e, p)).or_default().extend(&urls);
            }
        }
        let flags = match (bits, sets) {
            (0, _) => TEXT,
            (_, true) => BOTTOM | TEXT | mark_flags(bits),
            (_, false) => BOTTOM | TEXT,
        };
        for id in urls {
            self.refer(e, id, REFERENCE_COST, flags);
        }
    }

    fn element(&mut self, node: usvg::roxmltree::Node<'a, '_>) {
        let i = node.id().get_usize();
        let name = node.tag_name().name();
        let mut styled = false;
        for a in node.attributes() {
            let v = a.value();
            let read = ATTRIBUTE_NS.contains(&a.namespace().unwrap_or(""));
            match a.name() {
                "href" if name != "a" => {
                    if let Some(id) = v.trim_start().strip_prefix('#') {
                        let flags = match name {
                            "use" => TREE | TEXT,
                            "tref" => 0,
                            _ => TEXT,
                        };
                        self.refer(i, id, REFERENCE_COST, flags);
                    }
                    self.declare(i, "href", v, false);
                }
                // usvg splits the first attribute whose local name is `style`, whatever its
                // prefix (`attribute("style")` matches the local name; follow-up review of
                // 6b3cffbb, 2: an `x:style` paint cycle overflowed usvg's stack).
                "style" if !styled => {
                    styled = true;
                    self.own[i].copy = self.own[i].copy.saturating_add(css::declaration_bytes(v));
                    let mut painted = std::collections::HashSet::new();
                    for d in simplecss::DeclarationTokenizer::from(v) {
                        if paint_bits(d.name) != 0 {
                            painted.extend(local_urls(d.value));
                            self.declare(i, d.name, d.value, true);
                        }
                    }
                    // Every other `url(#…)` in it, as an edge of its own.
                    for id in local_urls(v) {
                        if !painted.contains(id) {
                            self.refer(i, id, REFERENCE_COST, TEXT);
                        }
                    }
                }
                // `marker` is a property of style sheets only, not an attribute.
                n => self.declare(i, n, v, read && n != "marker"),
            }
        }
    }
}

/// Refuses what usvg would recurse, loop, allocate or spin past its bounds on (see the module
/// doc).
///
/// `cost` (with faces only) is what laying out each character takes (bytes): text is then
/// bounded by [`MAX_TEXT_MEMORY`](super::super::MAX_TEXT_MEMORY) too. Answers what all text
/// takes (0 without `cost`).
pub(crate) fn check(
    doc: &usvg::roxmltree::Document,
    cost: Option<&dyn Fn(char) -> u64>,
) -> Result<u64, String> {
    let nodes: Vec<usvg::roxmltree::Node> = doc.descendants().collect();
    let n = nodes.len() + 1;
    let elements: Vec<usvg::roxmltree::Node> =
        nodes.iter().copied().filter(|e| e.is_element()).collect();
    let mut g = Graph {
        ids: HashMap::new(),
        edges: vec![Vec::new(); n],
        own: vec![Own::default(); n],
        target: vec![false; n],
        sets: vec![0; n],
        paint: HashMap::new(),
        made: 0,
    };
    for e in &elements {
        // Every `id`, whatever its prefix: usvg links by the first one (roxmltree's
        // `attribute("id")` matches the local name) and names elements by any in the SVG, xlink,
        // xml or no namespace (follow-up review of 6b3cffbb, 2).
        let mut own: Vec<&str> = Vec::new();
        for a in e.attributes().filter(|a| a.name() == "id") {
            let id = a.value().trim();
            if !own.contains(&id) {
                own.push(id);
                g.ids.entry(id).or_default().push(e.id().get_usize());
            }
        }
    }
    let idx = |node: usvg::roxmltree::Node| node.id().get_usize();
    let parent = |node: usvg::roxmltree::Node| node.parent_element().map(idx);
    // Depth (ancestors) and the text each node holds: all of it, and as laid out in a text.
    let mut ancestors = vec![0u64; n];
    for e in &elements {
        ancestors[idx(*e)] = parent(*e).map_or(0, |p| ancestors[p] + 1);
    }
    let mut all_text = vec![0u64; n];
    // And what laying it out takes with the faces (bytes; none without faces).
    let mut all_memory = vec![0u64; n];
    for node in nodes.iter().rev() {
        if node.is_text() {
            let t = node.text().unwrap_or("");
            all_text[idx(*node)] = t.chars().count() as u64;
            if let Some(cost) = cost {
                all_memory[idx(*node)] = t.chars().fold(0u64, |m, c| m.saturating_add(cost(c)));
            }
        }
        if let Some(p) = node.parent() {
            all_text[idx(p)] = all_text[idx(p)].saturating_add(all_text[idx(*node)]);
            all_memory[idx(p)] = all_memory[idx(p)].saturating_add(all_memory[idx(*node)]);
        }
    }
    // usvg reads `xlink:href`, else `href`: the most text any of them names.
    let tref_targets = |node: usvg::roxmltree::Node, of: &[u64]| -> u64 {
        node.attributes()
            .filter(|a| a.name() == "href")
            .filter_map(|a| a.value().trim_start().strip_prefix('#'))
            .flat_map(keys)
            .flat_map(|k| g.ids.get(k).into_iter().flatten())
            .map(|&t| of[t])
            .max()
            .unwrap_or(0)
    };
    let tref_chars = |node: usvg::roxmltree::Node| tref_targets(node, &all_text);
    let tref_memory = |node: usvg::roxmltree::Node| tref_targets(node, &all_memory);
    let mut sub_chars = vec![0u64; n];
    for node in nodes.iter().rev() {
        let i = idx(*node);
        if node.is_text() {
            sub_chars[i] = all_text[i];
        } else if node.tag_name().name() == "tref" {
            sub_chars[i] = sub_chars[i].saturating_add(tref_chars(*node));
        }
        if let Some(p) = node.parent() {
            sub_chars[idx(p)] = sub_chars[idx(p)].saturating_add(sub_chars[i]);
        }
    }
    let mut in_text = vec![false; n];
    for e in &elements {
        let i = idx(*e);
        let name = e.tag_name().name();
        let outer = parent(*e).is_some_and(|p| in_text[p]);
        in_text[i] = TEXT_ELEMENTS.contains(&name) || outer;
        if name == "text" && !outer {
            let memory = cost.map(|_| text::Memory {
                text: &all_memory,
                tref: &tref_memory,
            });
            let c = text::text_cost(*e, &sub_chars, &tref_chars, memory);
            (g.own[i].chars, g.own[i].shaping, g.own[i].memory) = (c.chars, c.shaping, c.memory);
        }
        if name == "tref" && outer {
            g.own[i].trefs = 1;
        }
    }
    // Style sheets: each rule's shape, then its cost on every element, before any matching.
    let texts = css::sheets(doc);
    let parsed: Vec<simplecss::StyleSheet> = texts
        .iter()
        .map(|t| simplecss::StyleSheet::parse(t))
        .collect();
    let too_costly = || {
        format!(
            "the style sheets take more than {MAX_STYLE_MATCHES} selector-matching steps (a \
             simple selector against an element is one step; descendant combinators multiply \
             them)"
        )
    };
    let rules: Vec<(&simplecss::Rule, Shape)> = parsed
        .iter()
        .flat_map(|s| s.rules.iter())
        .map(|r| Shape::of(&r.selector).map(|s| (r, s)))
        .collect::<Result<_, _>>()?;
    text::variation_settings(
        &elements,
        &rules.iter().map(|(r, _)| *r).collect::<Vec<_>>(),
    )?;
    // A step reads at most the longest value of an attribute some selector reads.
    let reads: std::collections::HashSet<&str> = rules
        .iter()
        .flat_map(|(_, s)| s.reads().iter().map(String::as_str))
        .collect();
    let longest = if reads.is_empty() {
        0
    } else {
        elements
            .iter()
            .flat_map(|e| e.attributes())
            .filter(|a| reads.contains("") || (a.namespace().is_none() && reads.contains(a.name())))
            .map(|a| a.value().len() as u64)
            .max()
            .unwrap_or(0)
    };
    let weight = 1 + longest / VALUE_STEP;
    let all: u64 = rules
        .iter()
        .fold(0u64, |n, (_, s)| n.saturating_add(s.simples()));
    if all
        .saturating_mul(elements.len() as u64)
        .saturating_mul(weight)
        > MAX_STYLE_MATCHES
    {
        return Err(too_costly());
    }
    let simple = rules
        .iter()
        .filter(|(_, s)| s.is_simple())
        .fold(0u64, |n, (_, s)| n.saturating_add(s.last_len()));
    let mut style_total = 0u64;
    for e in &elements {
        let mut w = simple;
        for (_, s) in rules.iter().filter(|(_, s)| !s.is_simple()) {
            w = w.saturating_add(if s.last_matches(*e) {
                s.steps(ancestors[idx(*e)])
            } else {
                s.last_len()
            });
        }
        let w = w.saturating_mul(weight);
        g.own[idx(*e)].style = w;
        style_total = style_total.saturating_add(w);
        if style_total > MAX_STYLE_MATCHES {
            return Err(too_costly());
        }
    }
    // What usvg copies: each matched rule's declarations, per element (before the `<use>`s).
    let mut copied = 0u64;
    for (e, c) in elements.iter().zip(css::copies(&rules, &elements)) {
        g.own[idx(*e)].copy = c;
        copied = copied.saturating_add(c);
        if copied > MAX_STYLE_COPY_BYTES {
            return Err(too_much_copied());
        }
    }
    // Children, then each element's own references, then the rules that reference or inherit.
    for node in &nodes {
        if let Some(p) = node.parent().filter(|_| node.is_element()) {
            g.edges[idx(p)].push(Edge {
                to: idx(*node) as u32,
                hop: 1,
                flags: TREE | TEXT,
            });
        }
    }
    for e in &elements {
        g.element(*e);
        if g.full() {
            return Err(too_many_edges());
        }
    }
    let relevant = |r: &simplecss::Rule| {
        r.declarations.iter().any(|d| {
            !local_urls(d.value).is_empty()
                || (paint_bits(d.name) != 0 && d.value.trim().eq_ignore_ascii_case("inherit"))
        })
    };
    for (rule, shape) in rules.iter().filter(|(r, _)| relevant(r)) {
        for e in &elements {
            if shape.last_matches(*e) && rule.selector.matches(&XmlNode(*e)) {
                for d in &rule.declarations {
                    g.declare(idx(*e), d.name, d.value, true);
                }
            }
            if g.full() {
                return Err(too_many_edges());
            }
        }
    }
    inherit::inherit(&mut g, &elements);
    if g.full() {
        return Err(too_many_edges());
    }
    // Where markers are set, the shapes' marker placements (their paths read only then, and
    // only where a `marker-mid` can be drawn on them).
    if g.sets.iter().any(|s| s & 0b11100 != 0) {
        let mut drawn = vec![false; g.edges.len()];
        for e in &elements {
            drawn[idx(*e)] = drawn_in_place(*e);
        }
        let shown = walk::shown(&g.edges, idx(doc.root_element()), &drawn, &g.target);
        let mid = walk::under_mid(&g.edges, &shown);
        let mut budget = super::marks::MAX_ARC_CUBICS;
        for e in &elements {
            let i = idx(*e);
            (g.own[i].shapes, g.own[i].mids) = super::marks::placements(*e, mid[i], &mut budget);
        }
    }
    let total = walk::walk(idx(doc.root_element()), &g.edges, &g.own, n)?;
    if total.style > MAX_STYLE_MATCHES {
        return Err(too_costly());
    }
    if total.copy > MAX_STYLE_COPY_BYTES {
        return Err(too_much_copied());
    }
    if total.trefs.saturating_mul(nodes.len() as u64) > MAX_TREF_SCAN {
        return Err(format!(
            "{} tref elements in a document of {} nodes; at most {MAX_TREF_SCAN} node visits \
             to find their targets",
            total.trefs,
            nodes.len()
        ));
    }
    Ok(total.memory)
}

/// Whether usvg converts `e` where it is written, when the tree reaches it (`converter.rs`'s
/// `convert_element`: graphic elements, groups, `switch` and `svg`; svgtree reads `a` as a group
/// and drops an element of another namespace or an unknown name with what it holds).
fn drawn_in_place(e: usvg::roxmltree::Node) -> bool {
    matches!(e.tag_name().namespace(), None | Some(SVG_NS))
        && matches!(
            e.tag_name().name(),
            "g" | "a"
                | "switch"
                | "svg"
                | "use"
                | "circle"
                | "ellipse"
                | "image"
                | "line"
                | "path"
                | "polygon"
                | "polyline"
                | "rect"
                | "text"
        )
}

fn too_much_copied() -> String {
    format!(
        "style declarations copy more than {MAX_STYLE_COPY_BYTES} bytes into the elements they \
         apply to (each matched rule and `style` attribute, again for each `<use>` of them)"
    )
}

fn too_many_edges() -> String {
    format!(
        "references make more than {MAX_REFERENCE_EDGES} edges (an id several elements carry \
         is an edge to each)"
    )
}

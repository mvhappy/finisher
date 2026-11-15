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
//! - an id names **every** element that carries it (`id` or `xml:id`), compared without the
//!   white space around it (N2: svgtypes ends an IRI at a space only, so `#p&#9;` names `p\t`):
//!   usvg's `<use>` takes the first and its `links` the last, so all are edges.
//!
//! On that graph (iterative, so no input exhausts the stack) `SVG_UNSAFE` refuses:
//! - a cycle (usvg breaks only some 1- and 2-cycles);
//! - an expansion past [`NODES_LIMIT`] elements;
//! - a weighted depth past [`MAX_NESTING`] (an element counts 1, a reference
//!   [`REFERENCE_COST`]);
//! - text past [`MAX_TEXT_CHARS`] weighted characters ([`TEXT_SPAN_WEIGHT`](crate::svg_text::TEXT_SPAN_WEIGHT),
//!   [`POSITIONED_CHAR_WEIGHT`](crate::svg_text::POSITIONED_CHAR_WEIGHT)) or [`MAX_TEXT_SHAPING`](crate::svg_text::MAX_TEXT_SHAPING) shaping steps, a `tref` counting all
//!   the text of its target, and `tref` lookups past [`MAX_TREF_SCAN`] (`svg_text.rs`);
//! - a selector past [`MAX_SELECTOR_COMBINATORS`](crate::svg_css::MAX_SELECTOR_COMBINATORS) combinators, and style sheets past
//!   [`MAX_STYLE_MATCHES`] selector-matching steps, over the document before any rule is
//!   matched and over the `<use>`-expanded tree after (`svg_css.rs`).

use std::collections::HashMap;

use crate::svg_css::{self, Shape, XmlNode};
use crate::svg_sanitise::{MAX_NESTING, NODES_LIMIT, REFERENCE_COST, local_urls};
use crate::svg_text::{self, MAX_TREF_SCAN, TEXT_ELEMENTS};

pub use crate::svg_css::MAX_STYLE_MATCHES;
pub use crate::svg_text::MAX_TEXT_CHARS;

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
    style: u64,
    trefs: u64,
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
}

impl<'a> Graph<'a> {
    /// Edges from `from` to every element `id` may name.
    fn refer(&mut self, from: usize, id: &str, hop: u64, flags: u8) {
        let [a, b] = keys(id);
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
        let bits = paint_bits(name);
        let urls = local_urls(value);
        if bits != 0 && sets {
            let inherit = value.trim().eq_ignore_ascii_case("inherit");
            self.sets[e] |= u16::from(bits) | if inherit { u16::from(bits) << 8 } else { 0 };
            for p in (0..5u8).filter(|p| bits & (1 << p) != 0) {
                self.paint.entry((e, p)).or_default().extend(&urls);
            }
        }
        let flags = if bits != 0 { BOTTOM | TEXT } else { TEXT };
        for id in urls {
            self.refer(e, id, REFERENCE_COST, flags);
        }
    }

    fn element(&mut self, node: roxmltree::Node<'a, '_>) {
        let i = node.id().get_usize();
        let name = node.tag_name().name();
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
                // usvg splits only an unprefixed `style`.
                "style" if a.namespace().is_none() => {
                    let mut painted = Vec::new();
                    for d in simplecss::DeclarationTokenizer::from(v) {
                        if paint_bits(d.name) != 0 {
                            painted.extend(local_urls(d.value));
                            self.declare(i, d.name, d.value, true);
                        }
                    }
                    // Every other `url(#…)` in it, as an edge of its own.
                    for id in local_urls(v) {
                        if !painted.contains(&id) {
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
pub(crate) fn check(doc: &roxmltree::Document) -> Result<(), String> {
    let nodes: Vec<roxmltree::Node> = doc.descendants().collect();
    let n = nodes.len() + 1;
    let elements: Vec<roxmltree::Node> = nodes.iter().copied().filter(|e| e.is_element()).collect();
    let mut g = Graph {
        ids: HashMap::new(),
        edges: vec![Vec::new(); n],
        own: vec![Own::default(); n],
        target: vec![false; n],
        sets: vec![0; n],
        paint: HashMap::new(),
    };
    for e in &elements {
        for id in [e.attribute("id"), e.attribute((XML_NS, "id"))]
            .into_iter()
            .flatten()
        {
            g.ids.entry(id.trim()).or_default().push(e.id().get_usize());
        }
    }
    let idx = |node: roxmltree::Node| node.id().get_usize();
    let parent = |node: roxmltree::Node| node.parent_element().map(idx);
    // Depth (ancestors) and the text each node holds: all of it, and as laid out in a text.
    let mut ancestors = vec![0u64; n];
    for e in &elements {
        ancestors[idx(*e)] = parent(*e).map_or(0, |p| ancestors[p] + 1);
    }
    let mut all_text = vec![0u64; n];
    for node in nodes.iter().rev() {
        if node.is_text() {
            all_text[idx(*node)] = node.text().map_or(0, |t| t.chars().count() as u64);
        }
        if let Some(p) = node.parent() {
            all_text[idx(p)] = all_text[idx(p)].saturating_add(all_text[idx(*node)]);
        }
    }
    // usvg reads `xlink:href`, else `href`: the most text any of them names.
    let tref_chars = |node: roxmltree::Node| -> u64 {
        node.attributes()
            .filter(|a| a.name() == "href")
            .filter_map(|a| a.value().trim_start().strip_prefix('#'))
            .flat_map(keys)
            .flat_map(|k| g.ids.get(k).into_iter().flatten())
            .map(|&t| all_text[t])
            .max()
            .unwrap_or(0)
    };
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
            let c = svg_text::text_cost(*e, &sub_chars, &tref_chars);
            (g.own[i].chars, g.own[i].shaping) = (c.chars, c.shaping);
        }
        if name == "tref" && outer {
            g.own[i].trefs = 1;
        }
    }
    // Style sheets: each rule's shape, then its cost on every element, before any matching.
    let texts = svg_css::sheets(doc);
    let parsed: Vec<simplecss::StyleSheet> = texts
        .iter()
        .map(|t| simplecss::StyleSheet::parse(t))
        .collect();
    let too_costly = || {
        format!(
            "the style sheets take more than {MAX_STYLE_MATCHES} selector-matching steps (a \
             rule against an element is one step; descendant combinators multiply them)"
        )
    };
    let count: usize = parsed.iter().map(|s| s.rules.len()).sum();
    if (count as u64).saturating_mul(elements.len() as u64) > MAX_STYLE_MATCHES {
        return Err(too_costly());
    }
    let rules: Vec<(&simplecss::Rule, Shape)> = parsed
        .iter()
        .flat_map(|s| s.rules.iter())
        .map(|r| Shape::of(&r.selector).map(|s| (r, s)))
        .collect::<Result<_, _>>()?;
    let simple = rules.iter().filter(|(_, s)| s.is_simple()).count() as u64;
    let mut style_total = 0u64;
    for e in &elements {
        let mut w = simple;
        for (_, s) in rules.iter().filter(|(_, s)| !s.is_simple()) {
            w = w.saturating_add(if s.last_matches(*e) {
                s.steps(ancestors[idx(*e)])
            } else {
                1
            });
        }
        g.own[idx(*e)].style = w;
        style_total = style_total.saturating_add(w);
        if style_total > MAX_STYLE_MATCHES {
            return Err(too_costly());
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
        }
    }
    inherit(&mut g, &elements);
    let total = walk(idx(doc.root_element()), &g.edges, &g.own, n)?;
    if total.style > MAX_STYLE_MATCHES {
        return Err(too_costly());
    }
    if total.trefs.saturating_mul(nodes.len() as u64) > MAX_TREF_SCAN {
        return Err(format!(
            "{} tref elements in a document of {} nodes; at most {MAX_TREF_SCAN} node visits \
             to find their targets",
            total.trefs,
            nodes.len()
        ));
    }
    Ok(())
}

/// The inherited-paint edges (see the module doc): from each referenced element to a node
/// standing for the paint its nearest ancestor that sets the property names, and from there
/// through `inherit` to the next.
fn inherit(g: &mut Graph, elements: &[roxmltree::Node]) {
    let idx = |node: roxmltree::Node| node.id().get_usize();
    let n = g.edges.len();
    // The nearest ancestor-or-self that sets each property.
    let mut up = vec![[NONE; 5]; n];
    for e in elements {
        let i = idx(*e);
        let from = e.parent_element().map_or([NONE; 5], |p| up[idx(p)]);
        for p in 0..5 {
            up[i][p] = if g.sets[i] & (1 << p) != 0 {
                i as u32
            } else {
                from[p]
            };
        }
    }
    let parent: Vec<u32> = {
        let mut v = vec![NONE; n];
        for e in elements {
            v[idx(*e)] = e.parent_element().map_or(NONE, |p| idx(p) as u32);
        }
        v
    };
    let inherits = |g: &Graph, a: usize, p: usize| g.sets[a] & (1 << (p + 8)) != 0;
    let above = |a: usize, p: usize| match parent[a] {
        NONE => NONE,
        q => up[q as usize][p],
    };
    let targets: Vec<usize> = elements
        .iter()
        .filter(|t| g.target[idx(**t)] && !UNPAINTED.contains(&t.tag_name().name()))
        .map(|t| idx(*t))
        .collect();
    let mut nodes: HashMap<(usize, usize), Option<usize>> = HashMap::new();
    for t in targets {
        for p in 0..5 {
            let start = match up[t][p] {
                s if s as usize == t && inherits(g, t, p) => above(t, p),
                s if s as usize == t => NONE,
                s => s,
            };
            if start == NONE {
                continue;
            }
            // The chain of ancestors that set the property, through `inherit`, top first.
            let mut chain = vec![start as usize];
            while let Some(&a) = chain.last() {
                if nodes.contains_key(&(a, p)) || !inherits(g, a, p) {
                    break;
                }
                match above(a, p) {
                    NONE => break,
                    b => chain.push(b as usize),
                }
            }
            for &a in chain.iter().rev() {
                if nodes.contains_key(&(a, p)) {
                    continue;
                }
                let next = match above(a, p) {
                    b if b != NONE && inherits(g, a, p) => {
                        nodes.get(&(b as usize, p)).copied().flatten()
                    }
                    _ => None,
                };
                let urls = g.paint.get(&(a, p as u8)).cloned().unwrap_or_default();
                let v = (!urls.is_empty() || next.is_some()).then(|| {
                    let v = g.edges.len();
                    g.edges.push(Vec::new());
                    g.own.push(Own::default());
                    g.target.push(false);
                    for id in urls {
                        g.refer(v, id, REFERENCE_COST, TEXT);
                    }
                    if let Some(next) = next {
                        g.edges[v].push(Edge {
                            to: next as u32,
                            hop: 0,
                            flags: TEXT,
                        });
                    }
                    v
                });
                nodes.insert((a, p), v);
            }
            if let Some(v) = nodes[&(start as usize, p)] {
                g.edges[t].push(Edge {
                    to: v as u32,
                    hop: 0,
                    flags: BOTTOM | TEXT,
                });
            }
        }
    }
}

/// The depth-first walk over `edges` from `root`: cycles, expansion, depth and text per node,
/// and the totals at the root. Nodes from `elements` on stand for inherited paint (no element
/// of their own).
fn walk(root: usize, edges: &[Vec<Edge>], own: &[Own], elements: usize) -> Result<Own, String> {
    let n = edges.len();
    let limit = u64::from(NODES_LIMIT);
    let mut mark = vec![0u8; n];
    let (mut cost, mut depth) = (vec![0u64; n], vec![0u64; n]);
    let mut sum = vec![Own::default(); n];
    let mut stack = vec![(root, false)];
    while let Some((i, exit)) = stack.pop() {
        if exit {
            let real = u64::from(i < elements);
            let (mut total, mut base, mut s) = (real, real, own[i]);
            for e in &edges[i] {
                let (t, hop) = (e.to as usize, u64::from(e.hop));
                total = total.saturating_add(cost[t]);
                if e.flags & BOTTOM == 0 {
                    base = base.max(depth[t].saturating_add(hop));
                }
                if e.flags & TEXT != 0 {
                    s.chars = s.chars.saturating_add(sum[t].chars);
                    s.shaping = s.shaping.saturating_add(sum[t].shaping);
                }
                if e.flags & TREE != 0 {
                    s.style = s.style.saturating_add(sum[t].style);
                    s.trefs = s.trefs.saturating_add(sum[t].trefs);
                }
            }
            // A paint is used at the bottom of what holds it.
            let mut deepest = base;
            for e in edges[i].iter().filter(|e| e.flags & BOTTOM != 0) {
                let at = base.saturating_sub(1).saturating_add(u64::from(e.hop));
                deepest = deepest.max(at.saturating_add(depth[e.to as usize]));
            }
            if total > limit {
                return Err(format!(
                    "the SVG expands to more than {NODES_LIMIT} elements through references"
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
                    svg_text::TEXT_SPAN_WEIGHT,
                    svg_text::POSITIONED_CHAR_WEIGHT
                ));
            }
            if s.shaping > svg_text::MAX_TEXT_SHAPING {
                return Err(format!(
                    "the SVG's text takes more than {} steps to shape (a text chunk's characters \
                     times its spans)",
                    svg_text::MAX_TEXT_SHAPING
                ));
            }
            (cost[i], depth[i], sum[i], mark[i]) = (total, deepest, s, 2);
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

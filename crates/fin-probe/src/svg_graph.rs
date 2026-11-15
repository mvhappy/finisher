//! The SVG sanitiser's reference graph (6D Decision 13; Task 14 reviews B1, B1a–c): every edge
//! usvg's recursive conversion and resvg's render can follow, over-approximated, so cycles,
//! expansion, nesting depth and laid-out text are bounded before usvg sees the document.
//!
//! The edges are an element's children and its references:
//! - `href` (any namespace; not an `<a>`'s link) and every `url(#…)` in its attributes, its
//!   `style` included, which covers `<use>`, `feImage`, `textPath`, `tref` and the `href`
//!   templates of gradients, patterns and filters;
//! - every `url(#…)` of a `<style>` rule whose selector matches it, matched as usvg's
//!   `resolve_css` does (simplecss over the same element model; every `<style>` that is not
//!   of another `type`, each text child and their concatenation);
//! - an id names **every** element that carries it (`id` or `xml:id`): usvg's `<use>` takes the
//!   first and its `links` (`url(#…)` and other `href`s) the last, so both are edges.
//!
//! On that graph (iterative, so no input exhausts the stack): a cycle is refused (usvg breaks
//! only some 1- and 2-cycles); the expansion past [`NODES_LIMIT`] elements; the weighted depth
//! past [`MAX_NESTING`]; and the characters laid out as text past [`MAX_TEXT_CHARS`] (usvg
//! allocates per character, a `<use>` of a text counting it again).

use std::collections::HashMap;

use crate::svg_sanitise::{MAX_NESTING, NODES_LIMIT, REFERENCE_COST, local_urls};

/// The most characters text elements may lay out (usvg allocates about 44 bytes for each).
pub const MAX_TEXT_CHARS: u64 = 1_000_000;
/// The most selector matches (style rules × elements) the graph makes, as usvg makes the same.
pub const MAX_STYLE_MATCHES: u64 = 50_000_000;

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const TEXT_ELEMENTS: [&str; 4] = ["text", "tspan", "textPath", "tref"];

/// A roxmltree element as simplecss sees it: usvg's own `XmlNode`, line for line.
struct XmlNode<'a, 'input>(roxmltree::Node<'a, 'input>);

impl simplecss::Element for XmlNode<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent_element().map(XmlNode)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(XmlNode)
    }

    fn has_local_name(&self, local_name: &str) -> bool {
        self.0.tag_name().name() == local_name
    }

    fn attribute_matches(&self, local_name: &str, operator: simplecss::AttributeOperator) -> bool {
        self.0
            .attribute(local_name)
            .is_some_and(|v| operator.matches(v))
    }

    fn pseudo_class_matches(&self, class: simplecss::PseudoClass) -> bool {
        matches!(class, simplecss::PseudoClass::FirstChild) && self.prev_sibling_element().is_none()
    }
}

/// The local `#id`s an element's own attributes reference.
fn attribute_refs<'a>(node: roxmltree::Node<'a, '_>) -> Vec<&'a str> {
    let link = node.tag_name().name() == "a";
    let mut out = Vec::new();
    for a in node.attributes() {
        let v = a.value();
        if a.name() == "href"
            && !link
            && let Some(id) = v.trim().strip_prefix('#')
        {
            out.push(id);
        }
        out.extend(local_urls(v));
    }
    out
}

/// The style sheets usvg applies, as texts: each `<style>` that is untyped or `text/css`, its
/// text children one by one and joined (usvg reads the first; the union is a superset).
fn sheets<'a>(doc: &'a roxmltree::Document) -> Vec<std::borrow::Cow<'a, str>> {
    let mut out = Vec::new();
    for s in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "style")
    {
        if s.attribute("type").is_some_and(|t| t != "text/css") {
            continue;
        }
        let parts: Vec<&str> = s.children().filter_map(|c| c.text()).collect();
        if parts.len() > 1 {
            out.push(parts.concat().into());
        }
        out.extend(parts.into_iter().map(Into::into));
    }
    out
}

/// Refuses what usvg would recurse, loop or allocate past its bounds on (see the module doc).
pub(crate) fn check(doc: &roxmltree::Document) -> Result<(), String> {
    let n = doc.descendants().count() + 1;
    let elements: Vec<roxmltree::Node> = doc.descendants().filter(|e| e.is_element()).collect();
    let mut ids: HashMap<&str, Vec<usize>> = HashMap::new();
    for e in &elements {
        for id in [e.attribute("id"), e.attribute((XML_NS, "id"))]
            .into_iter()
            .flatten()
        {
            ids.entry(id).or_default().push(e.id().get_usize());
        }
    }
    // Children first, then references.
    let mut edges: Vec<Vec<(usize, bool)>> = vec![Vec::new(); n];
    let mut chars = vec![0u64; n];
    let mut in_text = vec![false; n];
    for node in doc.descendants() {
        let i = node.id().get_usize();
        let parent = node.parent().map(|p| p.id().get_usize());
        if node.is_text() {
            if let Some(p) = parent.filter(|&p| in_text[p]) {
                chars[p] =
                    chars[p].saturating_add(node.text().map_or(0, |t| t.chars().count() as u64));
            }
            continue;
        }
        if !node.is_element() {
            continue;
        }
        in_text[i] =
            TEXT_ELEMENTS.contains(&node.tag_name().name()) || parent.is_some_and(|p| in_text[p]);
        if let Some(p) = parent.filter(|&p| p < n) {
            edges[p].push((i, false));
        }
        for id in attribute_refs(node) {
            for &t in ids.get(id).into_iter().flatten() {
                edges[i].push((t, true));
            }
        }
    }
    let texts = sheets(doc);
    let parsed: Vec<simplecss::StyleSheet> = texts
        .iter()
        .map(|t| simplecss::StyleSheet::parse(t))
        .collect();
    let rules: Vec<(&simplecss::Rule, Vec<&str>)> = parsed
        .iter()
        .flat_map(|s| s.rules.iter())
        .map(|r| {
            (
                r,
                r.declarations
                    .iter()
                    .flat_map(|d| local_urls(d.value))
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|(_, refs)| !refs.is_empty())
        .collect();
    let all_rules: u64 = parsed.iter().map(|s| s.rules.len() as u64).sum();
    if all_rules.saturating_mul(elements.len() as u64) > MAX_STYLE_MATCHES {
        return Err(format!(
            "the style sheets have {all_rules} rules for {} elements; at most {MAX_STYLE_MATCHES} \
             rule matches",
            elements.len()
        ));
    }
    for (rule, refs) in &rules {
        for e in &elements {
            if rule.selector.matches(&XmlNode(*e)) {
                let i = e.id().get_usize();
                for id in refs {
                    for &t in ids.get(id).into_iter().flatten() {
                        edges[i].push((t, true));
                    }
                }
            }
        }
    }
    walk(doc.root_element().id().get_usize(), &edges, &chars)
}

/// The depth-first walk over `edges` from `root`: cycles, expansion, depth and text.
fn walk(root: usize, edges: &[Vec<(usize, bool)>], own_chars: &[u64]) -> Result<(), String> {
    let n = edges.len();
    let limit = u64::from(NODES_LIMIT);
    let (mut mark, mut cost, mut depth, mut chars) =
        (vec![0u8; n], vec![0u64; n], vec![0u64; n], vec![0u64; n]);
    let mut stack = vec![(root, false)];
    while let Some((i, exit)) = stack.pop() {
        if exit {
            let (mut total, mut deepest, mut text) = (1u64, 1u64, own_chars[i]);
            for &(e, is_ref) in &edges[i] {
                total = total.saturating_add(cost[e]);
                text = text.saturating_add(chars[e]);
                let hop = if is_ref { REFERENCE_COST } else { 1 };
                deepest = deepest.max(depth[e].saturating_add(hop));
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
            if text > MAX_TEXT_CHARS {
                return Err(format!(
                    "the SVG lays out more than {MAX_TEXT_CHARS} characters of text"
                ));
            }
            (cost[i], depth[i], chars[i], mark[i]) = (total, deepest, text, 2);
            continue;
        }
        if mark[i] != 0 {
            continue;
        }
        mark[i] = 1;
        stack.push((i, true));
        for &(e, _) in &edges[i] {
            match mark[e] {
                1 => return Err("references form a cycle".into()),
                2 => {}
                _ => stack.push((e, false)),
            }
        }
    }
    Ok(())
}

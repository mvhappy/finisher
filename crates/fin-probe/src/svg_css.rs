//! The SVG sanitiser's style sheets (6D Task 14 re-reviews B1b, N3): the sheets usvg applies and
//! what matching them costs, bounded before anything matches a selector.
//!
//! usvg matches **every** rule against **every** element it parses (and again for each `<use>`
//! instance) with simplecss 0.2's matcher, which backtracks over every ancestor at each
//! descendant combinator, without memoising: `x g g g g` against 200 nested `<g>` is over a
//! minute. So a rule's cost on an element is bounded, without matching it, as simplecss's worst
//! case: `1` when the rightmost compound selector does not match the element, else
//! `compounds × Σ_{j ≤ k} C(ancestors, j)` for a selector of `k` descendant combinators (each
//! call is one compound against one element; child and adjacent-sibling combinators do not
//! branch). [`MAX_STYLE_MATCHES`] bounds the sum over rules and elements, here and over the
//! `<use>`-expanded tree (`svg_graph.rs`); [`MAX_SELECTOR_COMBINATORS`] bounds one selector.

use std::borrow::Cow;

/// The most selector-matching steps (one compound selector against one element) the style
/// sheets may cost, over every rule and every element usvg parses.
pub const MAX_STYLE_MATCHES: u64 = 50_000_000;
/// The most combinators one selector may have. Editors' exports (Illustrator's `.cls-N`,
/// Inkscape's and Figma's inline styles) write none, and hand-written sheets seldom more than
/// four; 16 keeps the cost bound's arithmetic small.
pub const MAX_SELECTOR_COMBINATORS: u64 = 16;

/// A roxmltree element as simplecss sees it: usvg's own `XmlNode`, line for line.
pub(crate) struct XmlNode<'a, 'input>(pub roxmltree::Node<'a, 'input>);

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

/// The style sheets usvg applies, as texts: each `<style>` that is untyped or `text/css`, its
/// text children one by one and joined (usvg reads the first; the union is a superset).
pub(crate) fn sheets<'a>(doc: &'a roxmltree::Document) -> Vec<Cow<'a, str>> {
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

/// One simple selector of a compound, owned (it is read back from the selector's text).
enum Simple {
    Type(String),
    Attribute(String, Op),
    FirstChild,
    /// A pseudo-class usvg never matches (`:hover`, `:lang(…)`, …).
    Never,
}

enum Op {
    Exists,
    Matches(String),
    Contains(String),
    StartsWith(String),
}

impl Op {
    fn matches(&self, v: &str) -> bool {
        use simplecss::AttributeOperator as A;
        match self {
            Op::Exists => true,
            Op::Matches(s) => A::Matches(s).matches(v),
            Op::Contains(s) => A::Contains(s).matches(v),
            Op::StartsWith(s) => A::StartsWith(s).matches(v),
        }
    }
}

/// What matching a rule's selector may cost.
pub(crate) struct Shape {
    /// Compound selectors (combinators + 1).
    compounds: u64,
    /// Descendant combinators, the ones simplecss backtracks over.
    branching: u64,
    /// The rightmost compound, or `None` when its text could not be read back (it then
    /// matches every element, which only overestimates).
    last: Option<Vec<Simple>>,
}

impl Shape {
    /// A selector's shape, read from its text (simplecss writes combinators as ` `, ` > ` and
    /// ` + `); `Err` past [`MAX_SELECTOR_COMBINATORS`].
    pub(crate) fn of(selector: &simplecss::Selector) -> Result<Shape, String> {
        use simplecss::SelectorToken as T;
        let text = selector.to_string();
        let tokens: Result<Vec<T>, _> = simplecss::SelectorTokenizer::from(text.as_str()).collect();
        let shape = match tokens {
            Ok(tokens) => {
                let (mut combinators, mut branching, mut last) = (0u64, 0u64, Vec::new());
                for t in tokens {
                    match t {
                        T::DescendantCombinator | T::ChildCombinator | T::AdjacentCombinator => {
                            combinators += 1;
                            branching += u64::from(t == T::DescendantCombinator);
                            last.clear();
                        }
                        T::UniversalSelector => {}
                        T::TypeSelector(n) => last.push(Simple::Type(n.into())),
                        T::ClassSelector(c) => {
                            last.push(Simple::Attribute("class".into(), Op::Contains(c.into())))
                        }
                        T::IdSelector(i) => {
                            last.push(Simple::Attribute("id".into(), Op::Matches(i.into())))
                        }
                        T::AttributeSelector(name, op) => {
                            use simplecss::AttributeOperator as A;
                            let op = match op {
                                A::Exists => Op::Exists,
                                A::Matches(v) => Op::Matches(v.into()),
                                A::Contains(v) => Op::Contains(v.into()),
                                A::StartsWith(v) => Op::StartsWith(v.into()),
                            };
                            last.push(Simple::Attribute(name.into(), op));
                        }
                        T::PseudoClass("first-child") => last.push(Simple::FirstChild),
                        T::PseudoClass(_) | T::LangPseudoClass(_) => last.push(Simple::Never),
                    }
                }
                Shape {
                    compounds: combinators + 1,
                    branching,
                    last: Some(last),
                }
            }
            Err(_) => {
                // Every space, `>` and `+` may be a combinator, each a descendant one.
                let n = text.bytes().filter(|b| b" >+".contains(b)).count() as u64;
                Shape {
                    compounds: n + 1,
                    branching: n,
                    last: None,
                }
            }
        };
        if shape.compounds - 1 > MAX_SELECTOR_COMBINATORS {
            return Err(format!(
                "a style rule's selector has more than {MAX_SELECTOR_COMBINATORS} combinators"
            ));
        }
        Ok(shape)
    }

    /// Whether the rightmost compound matches `node` (as simplecss's `match_selector`).
    pub(crate) fn last_matches(&self, node: roxmltree::Node) -> bool {
        let Some(last) = &self.last else {
            return true;
        };
        last.iter().all(|s| match s {
            Simple::Type(n) => node.tag_name().name() == n,
            Simple::Attribute(n, op) => node.attribute(n.as_str()).is_some_and(|v| op.matches(v)),
            Simple::FirstChild => node.prev_sibling_element().is_none(),
            Simple::Never => false,
        })
    }

    /// Whether the selector is one compound (its cost is one step on any element).
    pub(crate) fn is_simple(&self) -> bool {
        self.compounds == 1
    }

    /// simplecss's most steps matching this selector against an element with `ancestors`
    /// element ancestors whose rightmost compound matches: each step is one compound against
    /// one element, identified by the ancestors chosen at descendant combinators so far.
    pub(crate) fn steps(&self, ancestors: u64) -> u64 {
        let (mut c, mut sum) = (1u128, 1u128);
        for j in 1..=u128::from(self.branching.min(ancestors)) {
            c = c * (u128::from(ancestors) - j + 1) / j;
            sum += c;
        }
        u64::try_from(sum.saturating_mul(u128::from(self.compounds))).unwrap_or(u64::MAX)
    }
}

//! `naga` validation of a pack's WGSL against stage ABI 1 (pl §10.4): the module is the prelude,
//! the host's bindings and the pack's source ([`super::prelude::module_source`]), parsed and
//! validated whole; the pack declares no resource (`stageBinding`: any binding, storage buffer
//! or workgroup variable), uses no atomic or derivative and parses and validates
//! (`stageSource`); each pass's entry is a fragment entry (`stagePasses`) whose interface fits
//! the host's pipeline ([`super::interface`], `stageSource`), and what each reads
//! is read off `naga`'s analysis for the pass rules ([`super::passes`]).
//!
//! A problem in the pack's source carries its 1-based line and column in that file.

use naga::valid::{Capabilities, ModuleInfo, ValidationFlags, Validator};
use naga::{AddressSpace, Expression, Module, ShaderStage, Span, TypeInner};

use super::passes::{PassDecl, check_reads};
use super::prelude::{Bound, StageShape, bindings, module_source};

/// One refusal of a stage entry: `PLUGIN_MANIFEST_INVALID`'s `reason`, its message, the JSON
/// pointer below the entry it is about (`/wgsl`, `/passes/1/size`, …), and where in the WGSL
/// file when the source is at fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageProblem {
    pub reason: &'static str,
    pub message: String,
    pub pointer: String,
    /// 1-based, in the pack's WGSL file.
    pub line: Option<u32>,
    pub column: Option<u32>,
    /// The pass entry it is about.
    pub entry: Option<String>,
}

impl StageProblem {
    pub(crate) fn new(reason: &'static str, pointer: impl Into<String>, message: String) -> Self {
        StageProblem {
            reason,
            message,
            pointer: pointer.into(),
            line: None,
            column: None,
            entry: None,
        }
    }

    pub(crate) fn entry(mut self, entry: &str) -> Self {
        self.entry = Some(entry.to_string());
        self
    }
}

/// What a valid module's passes read: per pass, in order, the host bindings its entry uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageModule {
    pub reads: Vec<Vec<Bound>>,
}

/// Where `offset` (into the whole module) falls in the pack's source starting at `at`: its line
/// and column, both 1-based; `None` inside the host's part.
fn locate(source: &str, at: usize, offset: usize) -> Option<(u32, u32)> {
    let local = offset.checked_sub(at)?;
    let before = source.get(..local.min(source.len()))?;
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |i| i + 1) + 1;
    Some((u32::try_from(line).ok()?, u32::try_from(column).ok()?))
}

fn source_problem(
    source: &str,
    at: usize,
    span: Option<Span>,
    reason: &'static str,
    what: String,
) -> StageProblem {
    let mut p = StageProblem::new(reason, "/wgsl", what);
    if let Some((line, column)) = span
        .and_then(|s| s.to_range())
        .and_then(|r| locate(source, at, r.start))
    {
        p.message = format!("{line}:{column}: {}", p.message);
        p.line = Some(line);
        p.column = Some(column);
    }
    p
}

/// Parses and validates `source` as an entry of `shape` whose passes are `passes`.
pub fn validate_source(
    shape: &StageShape,
    passes: &[PassDecl],
    source: &str,
) -> Result<StageModule, Vec<StageProblem>> {
    let (text, at) = module_source(shape, source);
    let module = naga::front::wgsl::parse_str(&text).map_err(|e| {
        let span = e.labels().next().map(|(s, _)| s);
        vec![source_problem(
            source,
            at,
            span,
            "stageSource",
            e.message().to_string(),
        )]
    })?;
    let mut out = Vec::new();
    resources(&module, shape, source, at, &mut out);
    forbidden(&module, source, at, &mut out);
    if !out.is_empty() {
        return Err(out);
    }
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .map_err(|e| {
            let span = e.spans().next().map(|(s, _)| *s);
            vec![source_problem(
                source,
                at,
                span,
                "stageSource",
                e.as_inner().to_string(),
            )]
        })?;
    let reads = entries(&module, &info, shape, passes, source, &mut out);
    out.extend(check_reads(passes, &reads));
    if out.is_empty() {
        Ok(StageModule { reads })
    } else {
        Err(out)
    }
}

/// Every global the host did not declare: a binding, a storage buffer, workgroup memory.
fn resources(m: &Module, shape: &StageShape, source: &str, at: usize, out: &mut Vec<StageProblem>) {
    let host: Vec<String> = bindings(shape).into_iter().map(|b| b.name).collect();
    for (h, g) in m.global_variables.iter() {
        let name = g.name.as_deref().unwrap_or_default();
        let declared_by_host = g.binding.is_some() && host.iter().any(|n| n == name);
        let what = match g.space {
            _ if declared_by_host => continue,
            AddressSpace::Private | AddressSpace::Function if g.binding.is_none() => continue,
            AddressSpace::Storage { .. } => "a storage buffer",
            AddressSpace::WorkGroup => "workgroup memory",
            _ => "a binding",
        };
        let span = m.global_variables.get_span(h);
        out.push(source_problem(
            source,
            at,
            Some(span),
            "stageBinding",
            format!("{name} declares {what}: a pack declares no resource (stage ABI 1)"),
        ));
    }
}

/// Naga's line breaks: what ends a `//` comment.
fn line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// `source` with its comments (`//` to the next line break, nested `/* */`) blanked to spaces,
/// a space per byte and line breaks kept, so every byte offset and line stays where it was.
fn blank_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.char_indices().peekable();
    let blank = |out: &mut String, c: char| {
        if line_break(c) {
            out.push(c);
        } else {
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
        }
    };
    let mut depth = 0usize;
    let mut line = false;
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        let rest = &source[i..];
        if line {
            line = !line_break(c);
            blank(&mut out, c);
        } else if rest.starts_with("/*") || (depth > 0 && rest.starts_with("*/")) {
            depth = if c == '/' { depth + 1 } else { depth - 1 };
            out.push_str("  ");
            chars.next();
        } else if depth > 0 {
            blank(&mut out, c);
        } else if c == '/' && next == Some('/') {
            line = true;
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// A problem with entry `entry`'s signature, at its `fn` in the pack's source (not in a comment).
fn entry_problem(source: &str, entry: &str, what: String) -> StageProblem {
    let mut p = StageProblem::new("stageSource", "/wgsl", format!("{entry}: {what}")).entry(entry);
    let code = blank_comments(source);
    let found = code.match_indices("fn").find(|(i, _)| {
        let before = code[..*i].chars().next_back();
        let rest = code[i + 2..].trim_start();
        before.is_none_or(|c| !c.is_alphanumeric() && c != '_')
            && rest.len() < code.len() - i - 2
            && rest
                .strip_prefix(entry)
                .is_some_and(|r| r.starts_with(|c: char| c == '(' || c.is_whitespace()))
    });
    if let Some((line, column)) = found.and_then(|(i, _)| locate(&code, 0, i)) {
        p.message = format!("{line}:{column}: {}", p.message);
        p.line = Some(line);
        p.column = Some(column);
    }
    p
}

/// Atomics and derivatives anywhere in the module.
fn forbidden(m: &Module, source: &str, at: usize, out: &mut Vec<StageProblem>) {
    for (h, t) in m.types.iter() {
        if matches!(t.inner, TypeInner::Atomic(_)) {
            let span = m.types.get_span(h);
            out.push(source_problem(
                source,
                at,
                Some(span),
                "stageSource",
                "an atomic: stage ABI 1 has none".into(),
            ));
            break;
        }
    }
    let functions = m
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(m.entry_points.iter().map(|e| &e.function));
    for f in functions {
        for (h, e) in f.expressions.iter() {
            if matches!(e, Expression::Derivative { .. }) {
                out.push(source_problem(
                    source,
                    at,
                    Some(f.expressions.get_span(h)),
                    "stageSource",
                    "a derivative (dpdx, dpdy, fwidth): stage ABI 1 has none".into(),
                ));
                return;
            }
        }
    }
}

/// Each pass's fragment entry and the host bindings it uses.
fn entries(
    m: &Module,
    info: &ModuleInfo,
    shape: &StageShape,
    passes: &[PassDecl],
    source: &str,
    out: &mut Vec<StageProblem>,
) -> Vec<Vec<Bound>> {
    let host = bindings(shape);
    passes
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let found = m
                .entry_points
                .iter()
                .position(|e| e.name == p.entry && e.stage == ShaderStage::Fragment);
            let Some(index) = found else {
                out.push(
                    StageProblem::new(
                        "stagePasses",
                        format!("/passes/{i}/entry"),
                        format!("{} is not a @fragment function of the module", p.entry),
                    )
                    .entry(&p.entry),
                );
                return Vec::new();
            };
            if let Some(why) = super::interface::check(m, &m.entry_points[index].function) {
                out.push(entry_problem(source, &p.entry, why));
            }
            let uses = info.get_entry_point(index);
            m.global_variables
                .iter()
                .filter(|(h, _)| !uses[*h].is_empty())
                .filter_map(|(_, g)| {
                    let name = g.name.as_deref()?;
                    host.iter().find(|b| b.name == name).map(|b| b.bound)
                })
                .collect()
        })
        .collect()
}

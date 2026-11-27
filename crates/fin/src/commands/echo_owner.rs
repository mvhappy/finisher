//! Which committed op belongs to which step of a write, for its echo (`echo.rs`, arch §9.2): a
//! step echoes a committed op's values only when the op is provably its own. One command owns
//! every op of its commit. A batch's or an apply's commit that this attempt sent is owned as
//! planned ([`exact`]); any other (a keyed retry answered from the log) is owned by what the
//! commit itself proves ([`derive`]), and an op nothing proves stays unowned, so its values are
//! `null`, never a fresh plan's or another line's (Task 3 design, 2026-11-20).

use std::collections::{BTreeMap, BTreeSet};

use fin_core::Op;
use serde_json::Value;

/// `op index → step index`.
pub(super) type Owner = Vec<Option<usize>>;

/// The ownership a commit this attempt sent has: each op the step that planned it
/// (`step_ops`, after the `pins` font pins the server planned, which no step owns). `None`
/// when the commit is not that plan (op count or kinds differ, e.g. a rebase changed it).
pub(super) fn exact(
    sent: &[Op],
    committed: &[Op],
    pins: usize,
    step_ops: &[usize],
) -> Option<Owner> {
    let same = sent.len() == committed.len()
        && sent.len() == pins + step_ops.len()
        && sent
            .iter()
            .zip(committed)
            .all(|(s, c)| s.name() == c.name());
    same.then(|| {
        (0..committed.len())
            .map(|i| i.checked_sub(pins).map(|j| step_ops[j]))
            .collect()
    })
}

/// How a write of several steps numbers the placeholders each step allocates
/// (`builder::suffixed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Suffix {
    /// `fin batch`: the step's input line, from 1. Blank lines count but are not part of the
    /// input a key covers, so the commit's line `l` is the retry's step `l - 1` at most.
    Line,
    /// `fin apply`: the edit's index, from 0, which the key covers: the commit's `i` is edit
    /// `i` exactly.
    Index,
}

impl Suffix {
    /// The numbering of a write whose step echo is `resolved`: `None` for one command (not an
    /// array), else what its steps are keyed by (`lines::result`: `index` or `line`), or
    /// `Some(None)` for steps keyed by neither, whose placeholders no rule numbers.
    fn of(resolved: &Value) -> Option<Option<Suffix>> {
        let first = resolved.as_array()?.first();
        Some(match first {
            Some(s) if s.get("index").is_some() => Some(Suffix::Index),
            Some(s) if s.get("line").is_some() => Some(Suffix::Line),
            _ => None,
        })
    }
}

/// The ownership of `committed`'s ops, for the write whose step echo is `resolved`: one
/// command (not an array) owns all; a commit of several steps this attempt `sent` (its ops,
/// font pins and each op's step) is owned as planned when it is that plan ([`exact`]), else by
/// what it proves ([`derive`], numbered as the steps are: [`Suffix::of`]; steps it cannot
/// number own nothing).
pub(super) fn owner(
    resolved: &Value,
    sent: Option<(&[Op], usize, &[usize])>,
    committed: &[Op],
    inputs: &[Value],
) -> Owner {
    let Some(suffix) = Suffix::of(resolved) else {
        return vec![Some(0); committed.len()];
    };
    sent.and_then(|(ops, pins, steps)| exact(ops, committed, pins, steps))
        .unwrap_or_else(|| match suffix {
            Some(suffix) => derive(committed, inputs, suffix),
            None => vec![None; committed.len()],
        })
}

/// A placeholder's kind, without the number a step's suffix gave it (a batch line or an
/// apply edit: `$split2_3` → `$split`, `$clip3` → `$clip`, `$audio` → `$audio`) nor a paper
/// edit's member number (`$cut2_1_3` → `$cut`).
pub(super) fn root(placeholder: &str) -> &str {
    let head = match placeholder.rsplit_once('_') {
        Some((head, line)) if digits(line) => head,
        _ => placeholder,
    };
    head.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_')
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// The kind and step number ([`Suffix`]) of a placeholder a step allocated
/// (`builder::suffixed`): `$split2_3` → (`$split`, 3), `$clip3` → (`$clip`, 3); `None`
/// without one.
fn placeholder_line(p: &str) -> Option<(&str, usize)> {
    let digit = |c: char| c.is_ascii_digit();
    let (head, line) = match p.rsplit_once('_') {
        // `_` is added only after a name ending in a digit.
        Some((head, line)) if head.ends_with(digit) => (head, line),
        Some(_) => return None,
        None => {
            let head = p.trim_end_matches(digit);
            (head, &p[head.len()..])
        }
    };
    let root = head.trim_end_matches(|c: char| digit(c) || c == '_');
    if root.len() < 2 || !digits(line) {
        return None;
    }
    Some((root, line.parse().ok()?))
}

/// The placeholder kinds each composable command may allocate (a test plans every
/// command's example to keep this complete). Keyframe keys are left out: a key the server
/// minted from a time-form op is `$kf<opIndex>`, indistinguishable from a line's `$kf<line>`;
/// keyframe ops are owned by [`claim`] instead.
pub(super) fn may_allocate(cmd: &str) -> &'static [&'static str] {
    match cmd {
        "asset.add" => &["$asset"],
        "clip.insert" => &["$clip", "$audio", "$link", "$split"],
        "image.insert" => &["$image", "$link", "$split"],
        "graphic.insert" => &["$graphic", "$link", "$split"],
        "item.insert" => &["$nested", "$link", "$split"],
        "item.split" => &["$split", "$link"],
        "item.link" => &["$link"],
        "track.add" => &["$track"],
        "effect.add" => &["$fx"],
        "mask.add" => &["$mk"],
        "marker.add" => &["$marker"],
        "bin.add" => &["$bin"],
        "style.add" => &["$style"],
        "timeline.add" => &["$timeline"],
        "caption.import" | "caption.split" => &["$cap"],
        "transition.set" => &["$transition"],
        // A paper edit's split parts, its links again and its transient stand-ins (8C Task 19).
        // `fin apply`'s `paper` edit is `transcript.cut|keep` by another spelling (7G Task 5).
        "transcript.cut" | "transcript.keep" | "paper" => &["$cut", "$link", "$gap"],
        _ => &[],
    }
}

/// Every kind [`may_allocate`] names.
const KINDS: &[&str] = &[
    "$asset",
    "$clip",
    "$audio",
    "$link",
    "$split",
    "$image",
    "$graphic",
    "$nested",
    "$track",
    "$fx",
    "$mk",
    "$marker",
    "$bin",
    "$style",
    "$timeline",
    "$cap",
    "$transition",
    "$cut",
    "$gap",
];

/// The fields naming an op's target, with their values.
type Target = Vec<(&'static str, Value)>;

/// The one op a step plans that names no new placeholder, by command: its kind and the fields
/// naming its target, as the input gives them (the op carries them as sent).
fn claim(cmd: &str, args: &Value) -> Option<(&'static str, Target)> {
    let item = || vec![("item", args["item"].clone())];
    let clip = || vec![("item", args["clip"].clone())];
    let key = || {
        vec![
            ("item", args["item"].clone()),
            ("path", args["path"].clone()),
        ]
    };
    Some(match cmd {
        "item.trim" => ("item.trim", item()),
        "clip.trim" => ("item.trim", clip()),
        "item.slip" => ("item.slip", item()),
        "item.slide" => ("item.slide", item()),
        "item.move" => ("item.move", item()),
        "item.delete" => ("item.delete", item()),
        "clip.delete" => ("item.delete", clip()),
        "keyframe.set" => ("keyframe.set", key()),
        "keyframe.remove" => ("keyframe.remove", key()),
        "track.remove" => ("track.remove", vec![("track", args["track"].clone())]),
        "caption.set-text" => ("caption.setText", item()),
        "caption.merge" => ("caption.merge", item()),
        _ => return None,
    })
}

/// The ownership a commit proves for a write whose steps' inputs are `inputs` (`{cmd, args}`),
/// numbered by `suffix`. An op allocating a placeholder belongs to the step its suffix names:
/// the suffixes map to steps by the one order-preserving assignment their kinds and numbers
/// allow (a batch commit's lines may be numbered otherwise than the retry's: blank lines are
/// not part of the input a key covers); none when it is not unique. A step's one
/// placeholder-less op ([`claim`]) is its own when as many unowned ops of that kind and target
/// remain as steps claim them, in order. Everything else stays unowned.
pub(super) fn derive(ops: &[Op], inputs: &[Value], suffix: Suffix) -> Owner {
    let cmds: Vec<&str> = inputs
        .iter()
        .map(|i| i["cmd"].as_str().unwrap_or(""))
        .collect();
    let mut owner = vec![None; ops.len()];
    // Each line's new placeholders (an op naming one an earlier op allocated refers to it).
    let mut seen = BTreeSet::new();
    let mut groups: BTreeMap<usize, (Vec<usize>, BTreeSet<&str>)> = BTreeMap::new();
    for (i, op) in ops.iter().enumerate() {
        // A keyframe's placeholder is the user's (`--key $name`) or `$kf<line>`, never a kind's
        // allocation: keyframe ops are owned by `claim` only.
        if matches!(op, Op::KeyframeSet(_)) {
            continue;
        }
        let Some(p) = op.allocates() else { continue };
        if !seen.insert(p) {
            continue;
        }
        if let Some((kind, line)) = placeholder_line(p).filter(|(k, _)| KINDS.contains(k)) {
            let g = groups.entry(line).or_default();
            g.0.push(i);
            g.1.insert(kind);
        }
    }
    let groups: Vec<_> = groups.into_iter().collect();
    // Steps plan their ops in order, so lines in op order or nothing is proven.
    let ordered = (groups.windows(2)).all(|w| w[0].1.0.iter().max() < w[1].1.0.iter().min());
    let lines: Vec<usize> = groups.iter().map(|(l, _)| *l).collect();
    let kinds: Vec<&BTreeSet<&str>> = groups.iter().map(|(_, g)| &g.1).collect();
    if let Some(steps) = ordered
        .then(|| align(&lines, &kinds, &cmds, suffix))
        .flatten()
    {
        for ((_, (members, _)), step) in groups.iter().zip(steps) {
            for &i in members {
                owner[i] = Some(step);
            }
        }
    }
    claim_by_count(ops, inputs, &cmds, &mut owner);
    owner
}

/// [`derive`]'s placeholder-less ops: per kind and target, the steps claiming one get the
/// unowned ops of it in order, when there are exactly as many.
fn claim_by_count(ops: &[Op], inputs: &[Value], cmds: &[&str], owner: &mut Owner) {
    let json: Vec<Value> = (ops.iter())
        .map(|op| serde_json::to_value(op).unwrap_or(Value::Null))
        .collect();
    let mut claims: BTreeMap<String, (&str, Target, Vec<usize>)> = BTreeMap::new();
    for (s, (cmd, input)) in cmds.iter().zip(inputs).enumerate() {
        let Some((kind, target)) = claim(cmd, &input["args"]) else {
            continue;
        };
        // A step owning an op of the kind already (a key its line suffix names) claims none.
        if (0..ops.len()).any(|i| owner[i] == Some(s) && ops[i].name() == kind) {
            continue;
        }
        let key = format!(
            "{kind} {}",
            Value::from_iter(target.iter().map(|(_, v)| v.clone()))
        );
        claims
            .entry(key)
            .or_insert((kind, target, Vec::new()))
            .2
            .push(s);
    }
    for (kind, target, steps) in claims.into_values() {
        let found: Vec<usize> = (0..ops.len())
            .filter(|&i| {
                owner[i].is_none()
                    && ops[i].name() == kind
                    && target.iter().all(|(k, v)| json[i].get(*k) == Some(v))
            })
            .collect();
        if found.len() == steps.len() {
            for (i, s) in found.into_iter().zip(steps) {
                owner[i] = Some(s);
            }
        }
    }
}

/// The one strictly increasing assignment of the commit's suffix groups (its `lines`, in
/// order, each allocating `kinds`) to steps (by command, `cmds`) that every step's
/// [`may_allocate`] admits and the numbers allow (`suffix`: a batch's line `l` is at most step
/// `l - 1`, and two groups `d` lines apart at most `d` steps apart; an apply's index `i` is
/// step `i`); `None` when none or several do.
fn align(
    lines: &[usize],
    kinds: &[&BTreeSet<&str>],
    cmds: &[&str],
    suffix: Suffix,
) -> Option<Vec<usize>> {
    let (g, n) = (lines.len(), cmds.len());
    if g == 0 {
        return Some(Vec::new());
    }
    let fits = |k: usize, p: usize| {
        let at = match suffix {
            Suffix::Line => lines[k] > p,
            Suffix::Index => lines[k] == p,
        };
        at && kinds[k]
            .iter()
            .all(|kind| may_allocate(cmds[p]).contains(kind))
    };
    // ways[k][p]: assignments of groups k.. with group k at step p, counted up to 2 (a sum
    // of capped counts below 2 is exact, and at 2 or more it means several).
    let mut ways = vec![vec![0u32; n]; g];
    for (p, w) in ways[g - 1].iter_mut().enumerate() {
        *w = u32::from(fits(g - 1, p));
    }
    for k in (0..g - 1).rev() {
        let gap = lines[k + 1] - lines[k];
        // from[q]: the sum of ways[k + 1][q..].
        let mut from = vec![0u32; n + 1];
        for q in (0..n).rev() {
            from[q] = from[q + 1] + ways[k + 1][q];
        }
        for p in 0..n {
            if fits(k, p) {
                let hi = (p + gap + 1).min(n);
                ways[k][p] = (from[p + 1] - from[hi.max(p + 1)]).min(2);
            }
        }
    }
    let total: u32 = ways[0].iter().sum();
    if total != 1 {
        return None;
    }
    let mut steps = Vec::with_capacity(g);
    let mut p = ways[0].iter().position(|&w| w == 1)?;
    steps.push(p);
    for k in 1..g {
        let hi = (p + lines[k] - lines[k - 1] + 1).min(n);
        p = (p + 1..hi).find(|&q| ways[k][q] == 1)?;
        steps.push(p);
    }
    Some(steps)
}

#[cfg(test)]
#[path = "echo_owner_tests.rs"]
mod tests;

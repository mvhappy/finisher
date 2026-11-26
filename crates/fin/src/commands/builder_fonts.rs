//! `Builder`'s font planning and echoes (plan 4C Decision 35): which txs are sent to
//! `fonts.plan`, and where `resolved.fonts` goes in the answer; the answer of a `fonts
//! repin` that changes nothing (#712), and of a transcript builder that changes nothing (8C
//! owner question 8 (a)).

use fin_core::{CoreError, ItemBody, Op};
use serde_json::{Value, json};

use super::Builder;
use crate::commands::Globals;

impl Builder<'_> {
    /// A transcript builder (`transcript cut|keep`, `caption resync`, `caption import
    /// --from-transcript`) whose `resolved.outcome` is `noop` (plan 8C owner question 8 (a)):
    /// `{kind: "noop", rev, resolved}`, `rev` the head as read, nothing committed or planned,
    /// as [`Builder::unchanged_repin`] answers; a `batch` or `apply` whose every step is one
    /// answers `{kind: "noop", rev, steps}`. Not when a step failed or a key already committed
    /// (that commit is the answer), nor when anything planned ops.
    pub(super) fn noop(&self, resolved: &Value) -> Option<Value> {
        let failed = self.deferred.is_some() || self.unplanned.is_some();
        if failed || self.replay.is_some() || !self.ops.is_empty() {
            return None;
        }
        match resolved.as_array() {
            Some(steps) => (!steps.is_empty()
                && steps.iter().all(|s| s["resolved"]["outcome"] == "noop"))
            .then(|| json!({ "kind": "noop", "rev": self.base.rev, "steps": steps })),
            None => (self.inputs.len() == 1 && resolved["outcome"] == "noop")
                .then(|| json!({ "kind": "noop", "rev": self.base.rev, "resolved": resolved })),
        }
    }

    /// `fin fonts repin` to the file the pin already holds (#712): `{kind: "unchanged",
    /// unchanged, rev, resolved}`, `rev` the head as read, and nothing committed (no rev, no
    /// record, nothing under an `--idem-key`), as `asset reprobe` answers `unchanged`. Only
    /// when every planned repin keeps its pin (catalog, file and face), the command is a lone
    /// `fonts repin` (a `batch` or `apply` of one, whose steps answer as an array, commits as
    /// before), it is no dry run (that answers its plan), and no key already committed (a retry
    /// answers its commit) nor any step failed (the failure answers).
    pub(super) fn unchanged_repin(&self, globals: &Globals, resolved: &Value) -> Option<Value> {
        let lone = !resolved.is_array()
            && matches!(self.inputs.as_slice(), [one] if one["cmd"] == "fonts.repin");
        let dry = globals.dry_run || self.backend.dry_run_only();
        let failed = self.deferred.is_some() || self.unplanned.is_some();
        if !lone || dry || failed || self.replay.is_some() || self.ops.is_empty() {
            return None;
        }
        let pins = &self.base.project.fonts.pins;
        let kept = (self.ops.iter())
            .all(|op| matches!(op, Op::FontRepin(r) if pins.get(&r.key) == Some(&r.pin)));
        kept.then(|| {
            json!({ "kind": "unchanged", "unchanged": true, "rev": self.base.rev, "resolved": resolved })
        })
    }

    /// The `font.pin` ops the server plans for this tx (Decision 35), and what
    /// `resolved.fonts` says. Nothing for a tx without caption text or styles, or for a
    /// lenient build that already failed locally (a retry: its commit holds its pins);
    /// offline, nothing is planned and `measured` is false. `floor`: the commit's (#720), sent
    /// with the ops so a server behind this build reads them as it will the tx.
    pub(super) fn plan_fonts(
        &self,
        floor: Option<u32>,
    ) -> Result<(Vec<Op>, Option<Value>), CoreError> {
        let failed = self.deferred.is_some() || self.unplanned.is_some();
        if !needs_fonts(&self.ops) || failed || self.replay.is_some() {
            return Ok((Vec::new(), None));
        }
        if self.backend.dry_run_only() {
            return Ok((
                Vec::new(),
                Some(json!({ "planned": [], "measured": false })),
            ));
        }
        let plan = self.backend.fonts_plan(&self.branch, &self.ops, floor)?;
        let planned: Vec<Value> = plan.ops.iter().map(pin_echo).collect();
        Ok((
            plan.ops,
            Some(json!({ "planned": planned, "notes": plan.notes })),
        ))
    }

    /// `resolved.fonts` of the answer: `planned`, this attempt's, for a commit it sent; for a
    /// commit answered from the log (`replayed`: a keyed retry, #682), as its first answer
    /// said: the pins `ops` (the commit's) hold before the command's own, and the notes of
    /// `fonts.plan` on the branch now (asked with no ops: a note is of the project, so it is the
    /// commit's while the head is). Nothing for a tx without caption text or styles, nor when
    /// `fonts.plan` fails: the commit is the answer all the same.
    pub(super) fn answered_fonts(
        &self,
        replayed: bool,
        ops: &[Op],
        planned: Option<Value>,
    ) -> Option<Value> {
        if !replayed {
            return planned;
        }
        if !needs_fonts(ops) || self.backend.dry_run_only() {
            return None;
        }
        // The pins fin prepended; a command whose own ops start with pins (`fonts pin` lines
        // first in a batch, one `font.pin` each) keeps those. Counted from the inputs, the same
        // on every attempt: a line that fails to plan on this one pushes no op.
        let lead = ops
            .iter()
            .take_while(|op| matches!(op, Op::FontPin(_)))
            .count();
        let own = (self.inputs.iter())
            .take_while(|i| i["cmd"] == "fonts.pin")
            .count();
        let pins = lead.saturating_sub(own);
        // No ops, so no floor (#720): the server reads nothing of this build's model.
        let notes = self.backend.fonts_plan(&self.branch, &[], None).ok()?.notes;
        let planned: Vec<Value> = ops[..pins].iter().map(pin_echo).collect();
        Some(json!({ "planned": planned, "notes": notes }))
    }
}

/// Whether `ops` may need font pins (plan 4C Decision 35): caption text or styles. Other ops
/// add no face and no script, so they are not sent to `fonts.plan`.
pub(super) fn needs_fonts(ops: &[Op]) -> bool {
    ops.iter().any(|op| {
        let name = op.name();
        name.starts_with("caption.")
            || name.starts_with("style.")
            || match op {
                Op::ItemInsert(i) => matches!(i.body, ItemBody::Caption { .. }),
                Op::ItemRestore(r) => matches!(r.item.body, ItemBody::Caption { .. }),
                _ => false,
            }
    })
}

/// What `resolved.fonts` says about one planned pin: its op, key and source.
pub(super) fn pin_echo(op: &Op) -> Value {
    let v = serde_json::to_value(op).unwrap_or(Value::Null);
    json!({ "op": op.name(), "key": v.get("key"), "fontSource": v.pointer("/pin/source") })
}

/// `resolved.fonts` on a single command's echo (an object).
pub(super) fn with_fonts(mut resolved: Value, fonts: &Option<Value>) -> Value {
    if let (Some(f), Some(map)) = (fonts, resolved.as_object_mut()) {
        map.insert("fonts".into(), f.clone());
    }
    resolved
}

/// Puts the echo on the document: a single command's part as `resolved`; a batch's list of
/// steps as `steps` (#571: `resolved` is one command's object), its fonts on the document.
pub(super) fn put_echo(doc: &mut Value, resolved: Value, fonts: Option<Value>) {
    if resolved.is_array() {
        doc["steps"] = resolved;
        if let Some(f) = fonts {
            doc["fonts"] = f;
        }
    } else {
        doc["resolved"] = resolved;
    }
}

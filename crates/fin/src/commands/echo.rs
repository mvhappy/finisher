//! A write's `resolved` echo when its answer is a commit this attempt did not plan exactly
//! (review #48): a keyed retry answered from the log (its plan applied the command a second
//! time, to the state the commit made, and only shapes the echo), a lost answer found by
//! `tx.get`, or a commit the server rebased over concurrent ones. Such a plan's values are
//! speculative, so every value that depends on state comes from the commit instead: from the
//! ops the step owns (`echo_owner`: provably its own, never another line's), its diff (what a
//! delete took) or the state right after it (an edge, a source in), which is known only when
//! the head of the commit's branch is that commit. A step with an owned insert, split, new
//! track or key echoes it in full even when the retry could not plan it; one with neither a
//! plan nor an owned op echoes `null`. A value the commit cannot tell is `null`, never the
//! speculative one; so is every value of a command this module has no rule for, unless it is
//! the input as given.

use fin_core::layout::style_key;
use fin_core::{ChangeKind, CommittedTx, Edge, EntityKind, ItemBody, Op, Project};
use serde_json::{Map, Value, json};

use super::echo_owner::root;
use super::item::edge_at;
use crate::addr;

/// Whether the planned echo is the commit's: the commit applied exactly the ops this attempt
/// sent (`sent`, in the canonical form the server stores, `fin_core::canonicalize`), straight
/// onto the rev its plan read. The caller checks that the commit is on the plan's branch.
pub(super) fn planned_is_committed(sent: &[Op], base_rev: u64, committed: &CommittedTx) -> bool {
    committed.rev == base_rev + 1 && committed.tx.ops == sent
}

/// Commands whose echo is the input as given, or what the unchanged project says of it (a
/// rate, a probe, an asset): the plan's echo holds, even planned a second time.
const INPUT_ONLY: &[&str] = &[
    "asset.add",
    "asset.update",
    "asset.move",
    "asset.remove",
    "bin.add",
    "bin.move",
    "bin.remove",
    "effect.add",
    "effect.move",
    "effect.remove",
    "marker.add",
    "marker.set",
    "marker.remove",
    "mask.set",
    "mask.remove",
    "mask.add",
    "mask.update",
    "mask.move",
    "mask.drop",
    "param.set",
    "project.set",
    "timeline.add",
    "timeline.set",
    "timeline.remove",
    "track.move",
    "track.set",
    "caption.split",
    "style.remove",
    "item.link",
    "transition.remove",
    "fonts.pin",
    "fonts.unpin",
];

/// Replaces the state-dependent values of `resolved` (one step's object, or a batch's
/// `[{line, cmd, resolved}]`; `inputs` holds each step's `{cmd, args}`) with the commit's.
/// `after`: the state right after the commit, when known.
pub(super) fn from_commit(
    resolved: &mut Value,
    inputs: &[Value],
    committed: &CommittedTx,
    after: Option<&Project>,
    owner: &[Option<usize>],
) {
    let mut ctx = Ctx {
        owner,
        step: 0,
        committed,
        ops: committed
            .tx
            .ops
            .iter()
            .map(|op| serde_json::to_value(op).unwrap_or(Value::Null))
            .collect(),
        used: vec![false; committed.tx.ops.len()],
        after,
        single: !resolved.is_array(),
    };
    match resolved {
        Value::Array(lines) => {
            for (step, (line, input)) in lines.iter_mut().zip(inputs).enumerate() {
                ctx.step = step;
                if let Some(r) = line.get_mut("resolved") {
                    ctx.step(r, input);
                }
            }
        }
        single => {
            if let Some(input) = inputs.first() {
                ctx.step(single, input);
            }
        }
    }
}

/// The op a step's echo describes, by command; and the echo key naming its item.
fn op_of(cmd: &str) -> Option<(&'static str, &'static str)> {
    Some(match cmd {
        "item.trim" => ("item.trim", "item"),
        "clip.trim" => ("item.trim", "clip"),
        "item.slip" => ("item.slip", "item"),
        "item.slide" => ("item.slide", "item"),
        "item.move" => ("item.move", "item"),
        "item.delete" => ("item.delete", "item"),
        "clip.delete" => ("item.delete", "clip"),
        _ => return None,
    })
}

/// Echo keys an op states itself (absolute or as sent): copied from the committed op.
const FROM_OP: [&str; 7] = ["at", "track", "delta", "edge", "mode", "value", "interp"];

/// Sets `key` of `map` when the echo has it (`None` is `null`).
fn set(map: &mut Map<String, Value>, key: &str, v: Option<Value>) {
    if let Some(slot) = map.get_mut(key) {
        *slot = v.unwrap_or(Value::Null);
    }
}

/// Sets `key` to `v`, or removes it (as the plan's `merge_echo` leaves out empty values).
fn put(map: &mut Map<String, Value>, key: &str, v: Option<Value>) {
    match v {
        Some(v) => map.insert(key.to_string(), v),
        None => map.remove(key),
    };
}

struct Ctx<'a> {
    committed: &'a CommittedTx,
    /// Each committed op's step (`echo_owner`); a step reads only its own.
    owner: &'a [Option<usize>],
    /// The step being echoed.
    step: usize,
    /// The committed ops as JSON.
    ops: Vec<Value>,
    used: Vec<bool>,
    after: Option<&'a Project>,
    /// One command, not a batch: the state after the commit is the state after its step.
    single: bool,
}

impl<'a> Ctx<'a> {
    /// The state right after op `i`, when known: after the commit, when `i` is its step's
    /// last op (one command, or the batch's last op).
    fn after(&self, i: Option<usize>) -> Option<&'a Project> {
        self.after
            .filter(|_| self.single || i.is_some_and(|i| i + 1 == self.ops.len()))
    }

    /// The id a reference names: a placeholder through the commit's bindings.
    fn id<'s>(&'s self, reference: &'s str) -> &'s str {
        self.committed
            .bindings
            .get(reference)
            .map_or(reference, String::as_str)
    }

    /// Whether op `i` is the step's own and not taken yet.
    fn mine(&self, i: usize) -> bool {
        !self.used[i] && self.owner.get(i).copied().flatten() == Some(self.step)
    }

    /// The step's first unused committed op named `name` whose fields match `fields`.
    fn find(&mut self, name: &str, fields: &[(&str, &Value)]) -> Option<usize> {
        let ops = &self.committed.tx.ops;
        let i = (0..ops.len()).find(|&i| {
            self.mine(i)
                && ops[i].name() == name
                && fields.iter().all(|(k, v)| self.ops[i].get(*k) == Some(*v))
        })?;
        self.used[i] = true;
        Some(i)
    }

    /// The step's first unused op named `name` allocating a `kind` placeholder (`$clip`).
    fn new_one(&self, name: &str, kind: &str) -> Option<usize> {
        (0..self.ops.len()).find(|&i| {
            self.mine(i)
                && self.committed.tx.ops[i].name() == name
                && self.committed.tx.ops[i].allocates().map(root) == Some(kind)
        })
    }

    fn take(&mut self, i: Option<usize>) -> Option<usize> {
        if let Some(i) = i {
            self.used[i] = true;
        }
        i
    }

    /// A step the retry could not plan (`r` is null), when it owns the op it made: the echo of
    /// that op, filled from it by [`Ctx::step`]. Else it stays null.
    fn unplanned(&self, r: &mut Value, cmd: &str, args: &Value) {
        let made = |name, kind| self.new_one(name, kind).map(|i| &self.ops[i]);
        *r = match cmd {
            "clip.insert" | "image.insert" | "graphic.insert" | "item.insert" => {
                let Some(op) = made("item.insert", insert_kind(cmd)) else {
                    return;
                };
                let mut e = json!({ "track": args["track"], "at": null, "mode": op["mode"] });
                for k in ["asset", "template", "nested"] {
                    if args.get(k).is_some() {
                        e[k] = args[k].clone();
                    }
                }
                if let Some(slots) = op.get("slots") {
                    e["slots"] = slots.clone();
                }
                e
            }
            "item.split" if made("item.split", "$split").is_some() => {
                json!({ "item": args["item"], "at": null })
            }
            "track.add" => match made("track.add", "$track") {
                Some(op) => json!({ "timeline": op["timeline"], "kind": args["kind"] }),
                None => return,
            },
            _ => return,
        };
    }

    fn step(&mut self, r: &mut Value, input: &Value) {
        let cmd = input["cmd"].as_str().unwrap_or_default();
        let args = &input["args"];
        if r.is_null() {
            self.unplanned(r, cmd, args);
        }
        let Some(map) = r.as_object_mut() else {
            return;
        };
        match cmd {
            "clip.insert" => self.insert(map, cmd, args["noAudio"] != true),
            "image.insert" | "graphic.insert" | "item.insert" => self.insert(map, cmd, false),
            "caption.import" => self.caption_import(map),
            "item.split" => self.split(map, args),
            "track.add" => self.track_add(map),
            "track.remove" => {
                let i = self.find("track.remove", &[]);
                set(map, "itemsTotal", i.map(|i| json!(self.removed(i).len())));
            }
            "caption.set-text" | "caption.merge" => {
                let item = args["item"].as_str().unwrap_or_default();
                let op = if cmd == "caption.merge" {
                    cmd
                } else {
                    "caption.setText"
                };
                let i = self.find(op, &[("item", &args["item"])]);
                let words = self.after(i).and_then(|p| {
                    let (_, _, it) = addr::item(p, self.id(item)).ok()?;
                    match &it.body {
                        ItemBody::Caption { block } => Some(json!(block.words.len())),
                        _ => None,
                    }
                });
                set(map, "words", words);
            }
            "transition.set" => self.transitions(map),
            // The style the commit gave the caption: a preset's copy (#316) is the commit's.
            "caption.style" => {
                let i = self.find("caption.setStyle", &[("item", &args["item"])]);
                set(map, "style", i.map(|i| self.ops[i]["style"].clone()));
            }
            "style.add" | "style.set" => {
                let style = map.get("style").and_then(Value::as_str).unwrap_or_default();
                let after = self
                    .after(None)
                    .and_then(|p| fin_core::captions::style_of(p, self.id(style)));
                set(map, "font", after.map(|s| json!(style_key(s))));
                // The style's copied area after the commit (#316), as its font key: `null` when
                // the commit cannot tell.
                set(map, "safeArea", after.map(|s| json!(s.safe_area)));
            }
            "keyframe.set" | "keyframe.remove" => self.keyframe(map, cmd, args),
            "fonts.repin" => set(map, "before", None),
            _ if op_of(cmd).is_some() => self.item_op(map, cmd),
            _ if INPUT_ONLY.contains(&cmd) => {}
            // No rule: only what the input says survives.
            _ => {
                for (k, v) in map.iter_mut() {
                    if args.get(k) != Some(v) {
                        *v = Value::Null;
                    }
                }
            }
        }
    }

    /// An insert (`$clip`, `$image`, `$graphic`, `$nested`): where the commit placed it, the
    /// splits it made first (`splits` on a clip's linked-audio path, else `split`), and a clip's
    /// audio leg and link. Values from an owned op are set even where the plan had none.
    fn insert(&mut self, map: &mut Map<String, Value>, cmd: &str, list: bool) {
        let kind = insert_kind(cmd);
        let found = self.new_one("item.insert", kind);
        let found = self.take(found);
        let placed = found.and_then(|i| match &self.committed.tx.ops[i] {
            Op::ItemInsert(i) => Some(i),
            _ => None,
        });
        let fill = |map: &mut Map<String, Value>, k: &str, v: Option<Value>| match v {
            Some(v) if placed.is_some() => drop(map.insert(k.to_string(), v)),
            v => set(map, k, v),
        };
        fill(map, "at", placed.map(|i| json!(i.at)));
        fill(map, "duration", placed.map(|i| json!(i.duration)));
        let source = placed.and_then(|i| match i.body {
            ItemBody::Clip { source_in, .. } => Some((source_in, i.duration)),
            _ => None,
        });
        if kind == "$clip" {
            fill(map, "in", source.map(|(s, _)| json!(s)));
            let out = source.and_then(|(s, d)| s.checked_add(d).ok());
            fill(map, "out", out.map(|o| json!(o)));
        }
        if kind == "$nested" {
            let shown = placed.and_then(|i| match i.body {
                ItemBody::Nested { source_in, .. } => Some(json!(source_in)),
                _ => None,
            });
            fill(map, "sourceIn", shown);
        }
        let splits = self.splits();
        if list {
            map.remove("split");
            put(map, "splits", (!splits.is_empty()).then(|| json!(splits)));
        } else {
            map.remove("splits");
            put(map, "split", splits.into_iter().next());
        }
        if kind == "$clip" {
            let leg = self.new_one("item.insert", "$audio");
            let leg = self.take(leg);
            put(
                map,
                "audio",
                leg.map(|i| json!({ "track": self.ops[i]["track"], "id": self.ops[i]["id"] })),
            );
        }
        let linked = self.new_one("item.link", "$link");
        let linked = self.take(linked);
        if kind == "$clip" {
            put(map, "link", linked.map(|i| self.ops[i]["id"].clone()));
        }
    }

    /// `caption import`: the caption inserts the step owns, as committed (#385), not the retry's
    /// import of a transcript or style that may have changed since: where the first lands, how
    /// many blocks, their placeholders (the commit's `bindings` keys), their words and the style
    /// they name (a preset's copy, #316). SRT `warnings` are the retry's reading of the file, so
    /// unknown. All `null` when the step owns no caption insert.
    fn caption_import(&mut self, map: &mut Map<String, Value>) {
        let mut caps = Vec::new();
        let mut style = None;
        for i in 0..self.ops.len() {
            if let Op::ItemInsert(ins) = &self.committed.tx.ops[i]
                && let ItemBody::Caption { block } = &ins.body
                && self.mine(i)
            {
                self.used[i] = true;
                caps.push((ins.at, ins.id.clone(), block.words.len()));
                style.get_or_insert_with(|| block.style.clone());
            }
        }
        set(map, "style", style.map(|s| json!(s)));
        let owned = (!caps.is_empty()).then_some(&caps);
        let at = owned.and_then(|c| c.iter().map(|(at, _, _)| *at).min());
        set(map, "at", at.map(|a| json!(a)));
        set(map, "blocks", owned.map(|c| json!(c.len())));
        let ids: Option<Vec<&String>> = owned.map(|c| c.iter().map(|(_, id, _)| id).collect());
        set(map, "items", ids.map(|ids| json!(ids)));
        let words = owned.map(|c| c.iter().map(|(_, _, n)| n).sum::<usize>());
        set(map, "words", words.map(|n| json!(n)));
        set(map, "warnings", None);
    }

    /// The step's `item.split` ops as the plan echoes them: `{item, cutOffset, id}`.
    fn splits(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        for (i, op) in self.committed.tx.ops.iter().enumerate() {
            if let Op::ItemSplit(s) = op
                && self.mine(i)
            {
                self.used[i] = true;
                out.push(json!({ "item": s.item, "cutOffset": s.offset, "id": s.id }));
            }
        }
        out
    }

    /// `item split`: the cuts and the link of the right parts from the ops; the time from the
    /// item's start after the commit (the left part keeps it) and the first cut's offset.
    fn split(&mut self, map: &mut Map<String, Value>, args: &Value) {
        let splits = self.splits();
        let item = args["item"].as_str().unwrap_or_default();
        let at = self.after(None).and_then(|p| {
            let (_, _, it) = addr::item(p, self.id(item)).ok()?;
            let offset: fin_core::Rational =
                serde_json::from_value(splits.first()?["cutOffset"].clone()).ok()?;
            it.start.checked_add(offset).ok()
        });
        map.insert("at".into(), at.map_or(Value::Null, |a| json!(a)));
        let linked = self.new_one("item.link", "$link");
        let linked = self.take(linked);
        put(map, "splits", Some(json!(splits)));
        put(map, "link", linked.map(|i| self.ops[i]["id"].clone()));
    }

    /// `track add`: the track the commit added, read after it; else what its op says.
    fn track_add(&mut self, map: &mut Map<String, Value>) {
        let found = self.new_one("track.add", "$track");
        let Some(i) = self.take(found) else {
            set(map, "index", None);
            set(map, "name", None);
            return;
        };
        let Op::TrackAdd(op) = &self.committed.tx.ops[i] else {
            return;
        };
        let found = self.after(Some(i)).and_then(|p| {
            let (tl, t) = addr::track(p, self.id(&op.id)).ok()?;
            let index = tl.tracks.iter().position(|x| x.id == t.id)?;
            Some((json!(index), json!(t.name)))
        });
        let (index, name) = found.unwrap_or((json!(op.index), json!(op.name)));
        map.insert("index".into(), index);
        map.insert("name".into(), name);
    }

    /// `transition set`: each transition's id from its committed op (a literal id is one the
    /// commit updated; a placeholder, one it added).
    fn transitions(&mut self, map: &mut Map<String, Value>) {
        let ids: Vec<String> = (0..self.ops.len())
            .filter(|&i| self.mine(i))
            .filter_map(|i| match &self.committed.tx.ops[i] {
                Op::TransitionSet(t) => Some(t.id.clone()),
                _ => None,
            })
            .collect();
        let count = map
            .get("transitions")
            .and_then(Value::as_array)
            .map(Vec::len);
        if count.is_some_and(|n| n != ids.len()) {
            map.insert("transitions".into(), Value::Null);
        }
        let Some(list) = map.get_mut("transitions").and_then(Value::as_array_mut) else {
            return;
        };
        for (t, id) in list.iter_mut().zip(ids) {
            let Some(t) = t.as_object_mut() else { continue };
            put(t, "updated", (!id.starts_with('$')).then_some(json!(true)));
            t.insert("id".into(), json!(id));
        }
    }

    /// A keyframe write: value and interpolation from its op; its time from the op, else the
    /// input (`--at`), else unknown. The key is `keyframe::echo_key`'s.
    fn keyframe(&mut self, map: &mut Map<String, Value>, cmd: &str, args: &Value) {
        let (item, path) = (args["item"].clone(), args["path"].clone());
        let i = self.find(cmd, &[("item", &item), ("path", &path)]);
        let op = i.map(|i| self.ops[i].clone()).unwrap_or(Value::Null);
        for k in ["value", "interp"] {
            if let (Some(slot), Some(v)) = (map.get_mut(k), op.get(k)) {
                *slot = v.clone();
            }
        }
        let at = op.get("at").filter(|a| !a.is_null()).cloned();
        if at.is_some() || args.get("at").is_none() {
            set(map, "at", at);
        }
    }

    fn item_op(&mut self, map: &mut Map<String, Value>, cmd: &str) {
        let Some((name, key)) = op_of(cmd) else {
            return;
        };
        let target = map.get(key).cloned().unwrap_or(Value::Null);
        let index = self.find(name, &[("item", &target)]);
        if let Some(i) = index {
            for k in FROM_OP {
                if let (Some(slot), Some(v)) = (map.get_mut(k), self.ops[i].get(k)) {
                    *slot = v.clone();
                }
            }
        }
        let Some(item) = target.as_str() else {
            for k in ["edgePosition", "start", "sourceIn", "items"] {
                set(map, k, None);
            }
            return;
        };
        let id = self.id(item).to_string();
        if name == "item.delete" {
            let items = index.map(|i| {
                let mut all = vec![item.to_string()];
                all.extend(self.removed(i).into_iter().filter(|x| x != item));
                json!(all)
            });
            set(map, "items", items);
            return;
        }
        let after = self.after(index);
        let edge =
            index.and_then(|i| serde_json::from_value::<Edge>(self.ops[i]["edge"].clone()).ok());
        let edge_v = |e: Edge| after.and_then(|p| edge_at(p, &id, e).ok());
        set(map, "edgePosition", edge.and_then(edge_v));
        set(map, "start", edge_v(Edge::Start));
        set(map, "sourceIn", after.and_then(|p| source_in(p, &id)));
        set(map, "items", after.and_then(|p| members(p, &id)));
    }

    /// The items op `i` of the commit removed.
    fn removed(&self, i: usize) -> Vec<String> {
        (self.committed.diff.changes.iter())
            .filter(|c| {
                c.op as usize == i && c.kind == EntityKind::Item && c.change == ChangeKind::Removed
            })
            .map(|c| c.id.clone())
            .collect()
    }
}

/// The placeholder kind an insert command allocates for its item.
fn insert_kind(cmd: &str) -> &'static str {
    match cmd {
        "clip.insert" => "$clip",
        "image.insert" => "$image",
        "graphic.insert" => "$graphic",
        _ => "$nested",
    }
}

fn source_in(project: &Project, item: &str) -> Option<Value> {
    let (_, _, it) = addr::item(project, item).ok()?;
    match &it.body {
        ItemBody::Clip { source_in, .. }
        | ItemBody::Graphic { source_in, .. }
        | ItemBody::Generator { source_in, .. }
        | ItemBody::Nested { source_in, .. } => Some(json!(source_in)),
        _ => None,
    }
}

fn members(project: &Project, item: &str) -> Option<Value> {
    let (_, _, it) = addr::item(project, item).ok()?;
    Some(json!(addr::link_members(project, it)))
}

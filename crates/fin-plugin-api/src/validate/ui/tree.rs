//! The declarative tree and its bindings (first-class spec §5.3, §5.4, §5.13; plan 8K Task 2):
//! every element, text, binding, command call, link and `when` of a surface. Reasons, all
//! `PLUGIN_MANIFEST_INVALID` at the offending pointer:
//! - `reserved {name}`: an element reserved for a later batch (`view`, 8H);
//! - `text`: a text that is not exactly a key (with `params`) or a `content` binding;
//! - `expr {problem}` (a form, limit or path problem) and `liveSource {source}` (a live source
//!   outside a `text`, `progress` or `meter` value: in a `when`, a command's arguments, a list's
//!   items, a thumbnail, a title), `liveSourceUnknown`, `contextPath {value}` (the path read);
//! - `stateUndeclared` (a `{state}` binding or `dependsOn` on a surface with no `state`),
//!   `statePointer`, `itemOutsideList`;
//! - `buttonTarget` (not exactly one of `command` and `url`), `linkOrigin` (a URL that is not a
//!   fixed `https` address under one of the plugin's declared `net` origins), `thumbRef` (a
//!   literal that is not an asset id or an artifact reference), `dropAccept`;
//! - `commandUnknown` (not one of the plugin's own commands), `argUnknown`, and for a field bound
//!   to a pending argument `argPointer` (the JSON pointer does not resolve in the command's
//!   `args` schema), `fieldKind` (the field's kind is not the argument's type) and `fieldRange`
//!   (the field admits a value the argument's schema does not: an enum value it lacks, or a
//!   bound it sets that the field leaves wider or open);
//!   `fieldTarget`, `fieldInput`.

use serde_json::{Number, Value, json};

use super::super::Invalid;
use crate::manifest::ui::context::{PathClass, classify, dotted, json_pointer, slot_target};
use crate::manifest::ui::expr::{Expr, ExprProblem};
use crate::manifest::ui::vocab::{
    ArgTarget, Bind, CommandCall, Element, FieldInput, FieldTarget, Text, ThumbRef,
};
use crate::manifest::{CommandContribution, Manifest};
use crate::permission::Permission;

/// What a surface's bindings may read.
#[derive(Clone, Copy)]
pub(super) struct Scope<'a> {
    pub m: &'a Manifest,
    /// The surface declares a state document.
    pub state: bool,
    /// Inside a list's item template.
    pub item: bool,
}

pub(super) fn esc(k: &str) -> String {
    k.replace('~', "~0").replace('/', "~1")
}

fn bad(at: &str, reason: &str, message: impl Into<String>) -> Invalid {
    Invalid::manifest(at, reason, message)
}

pub(super) fn when(e: Option<&Expr>, at: &str, out: &mut Vec<Invalid>) {
    let Some(e) = e else { return };
    let Err(err) = e.check() else { return };
    let ptr = format!("{at}{}", err.at);
    out.push(if err.problem == ExprProblem::LiveSource {
        let source = e
            .as_value()
            .pointer(&err.at)
            .cloned()
            .unwrap_or(Value::Null);
        bad(&ptr, "liveSource", err.message).with("source", source)
    } else {
        let problem = serde_json::to_value(err.problem).expect("a problem serialises");
        bad(&ptr, "expr", err.message).with("problem", problem)
    });
}

pub(super) fn bind(b: &Bind, at: &str, live: bool, s: Scope, out: &mut Vec<Invalid>) {
    let path = match b {
        Bind::State(_) if !s.state => {
            return out.push(bad(
                at,
                "stateUndeclared",
                "a state binding needs the surface's `state` schema",
            ));
        }
        Bind::State(p) | Bind::Item(p) if !json_pointer(p) => {
            return out.push(bad(
                at,
                "statePointer",
                format!("{p:?} is not a JSON pointer"),
            ));
        }
        Bind::Item(_) if !s.item => {
            return out.push(bad(
                at,
                "itemOutsideList",
                "an item binding is read only inside a list's item template",
            ));
        }
        Bind::State(_) | Bind::Item(_) => return,
        Bind::Context(p) | Bind::Live(p) => p,
    };
    let class = classify(path);
    let refuse =
        |reason: &str, message: String| bad(at, reason, message).with("source", path.as_str());
    match (b, class) {
        (Bind::Context(_), Some(PathClass::Context)) => {}
        (Bind::Live(_), Some(PathClass::Live)) if live => {}
        (_, Some(PathClass::Live)) => out.push(refuse(
            "liveSource",
            format!("{path} is a live source: only a text, progress or meter value may show one"),
        )),
        (Bind::Context(_), _) => out.push(
            bad(
                at,
                "contextPath",
                format!("{path:?} is not a host-context path"),
            )
            .with("value", path.as_str()),
        ),
        (_, _) => out.push(refuse(
            "liveSourceUnknown",
            format!("{path:?} is not a live source"),
        )),
    }
}

pub(super) fn text(t: &Text, at: &str, live: bool, s: Scope, out: &mut Vec<Invalid>) {
    match (&t.key, &t.content, &t.params) {
        (Some(_), None, params) => {
            for (name, b) in params.iter().flatten() {
                bind(b, &format!("{at}/params/{}", esc(name)), live, s, out);
            }
        }
        (None, Some(c), None) => bind(c, &format!("{at}/content"), live, s, out),
        _ => out.push(bad(
            at,
            "text",
            "a text is a message key (with params) or a content binding, exactly one",
        )),
    }
}

fn command<'a>(m: &'a Manifest, name: &str) -> Option<&'a CommandContribution> {
    m.contributes.commands.iter().find(|c| c.name == name)
}

pub(super) fn call(c: &CommandCall, at: &str, s: Scope, out: &mut Vec<Invalid>) {
    let Some(cmd) = command(s.m, &c.name) else {
        return out.push(
            bad(
                &format!("{at}/name"),
                "commandUnknown",
                format!("{:?} is not one of the plugin's commands", c.name),
            )
            .with("command", c.name.as_str()),
        );
    };
    let props = cmd.args.as_value().get("properties");
    for (name, b) in c.args.iter().flatten() {
        let ptr = format!("{at}/args/{}", esc(name));
        if props.and_then(|p| p.get(name)).is_none() {
            out.push(
                bad(
                    &ptr,
                    "argUnknown",
                    format!("{} has no argument {name:?}", c.name),
                )
                .with("command", c.name.as_str()),
            );
            continue;
        }
        bind(b, &ptr, false, s, out);
    }
}

fn origins(m: &Manifest) -> Vec<&str> {
    m.permissions
        .iter()
        .flat_map(|p| match p {
            Permission::Net { origins } => {
                origins.iter().map(|o| o.0.as_str()).collect::<Vec<&str>>()
            }
            _ => Vec::new(),
        })
        .collect()
}

/// A fixed `https` URL whose origin is one of the plugin's `net` origins, with no userinfo, no
/// template braces, whitespace or control characters.
fn link_ok(url: &str, origins: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    !authority.is_empty()
        && !authority.contains('@')
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "{}<>\"\\`".contains(c))
        && origins.contains(&format!("https://{authority}").as_str())
}

fn thumb_ok(s: &str) -> bool {
    use fin_core::ids::{IdKind, parse_id};
    parse_id(s, IdKind::Asset.prefix()).is_some()
        || fin_core::analysis::ArtifactRef::parse(s).is_ok()
}

pub(super) fn input(i: &FieldInput, at: &str, out: &mut Vec<Invalid>) {
    let ok = match i {
        FieldInput::Enum { values } => {
            !values.is_empty()
                && values
                    .iter()
                    .enumerate()
                    .all(|(n, v)| !values[..n].contains(v))
        }
        FieldInput::Int { min, max } | FieldInput::Number { min, max } => match (min, max) {
            (Some(a), Some(b)) => a.as_f64() <= b.as_f64(),
            _ => true,
        },
        FieldInput::Bool {} | FieldInput::String { .. } => true,
    };
    if !ok {
        out.push(bad(
            at,
            "fieldInput",
            "an enum names distinct values, at least one; a range's min is at most its max",
        ));
    }
}

/// The schema node `pointer` names in a command's `args`, through `properties`.
fn arg_node<'a>(args: &'a Value, pointer: &str) -> Option<&'a Value> {
    if pointer.is_empty() || !json_pointer(pointer) {
        return None;
    }
    pointer.split('/').skip(1).try_fold(args, |node, seg| {
        node.get("properties")?
            .get(seg.replace("~1", "/").replace("~0", "~"))
    })
}

fn kind_fits(i: &FieldInput, node: &Value) -> bool {
    let ty = node.get("type").and_then(Value::as_str);
    let has_enum = node.get("enum").is_some();
    match i {
        FieldInput::Bool {} => ty == Some("boolean"),
        FieldInput::Int { .. } => ty == Some("integer"),
        FieldInput::Number { .. } => ty == Some("number"),
        FieldInput::String { .. } => ty == Some("string") && !has_enum,
        FieldInput::Enum { .. } => ty == Some("string") && has_enum,
    }
}

/// The field admits only values the argument's schema node does: an enum's values are among
/// the node's, and each bound the node sets (`minimum`, `maximum`, `maxLength`) the field sets
/// too, at most as wide.
fn range_fits(i: &FieldInput, node: &Value) -> bool {
    let num = |k: &str| node.get(k).and_then(Value::as_f64);
    let tight = |own: Option<f64>, k: &str, inside: fn(f64, f64) -> bool| {
        num(k).is_none_or(|b| own.is_some_and(|o| inside(o, b)))
    };
    match i {
        FieldInput::Enum { values } => {
            node.get("enum").and_then(Value::as_array).is_some_and(|e| {
                values
                    .iter()
                    .all(|v| e.iter().any(|x| x.as_str() == Some(v.as_str())))
            })
        }
        FieldInput::Int { min, max } | FieldInput::Number { min, max } => {
            tight(min.as_ref().and_then(Number::as_f64), "minimum", |o, b| {
                o >= b
            }) && tight(max.as_ref().and_then(Number::as_f64), "maximum", |o, b| {
                o <= b
            })
        }
        FieldInput::String { max_length } => {
            tight(max_length.map(f64::from), "maxLength", |o, b| o <= b)
        }
        FieldInput::Bool {} => true,
    }
}

fn target(t: &FieldTarget, i: &FieldInput, at: &str, s: Scope, out: &mut Vec<Invalid>) {
    let (ok, what) = match t {
        FieldTarget::Param(p) => (dotted(p), "a param path"),
        FieldTarget::Slot(p) => (
            slot_target(p),
            "a slot path @<publisher>/<name>:<slot><pointer>",
        ),
        FieldTarget::Setting(k) => (dotted(k), "a settings key"),
        FieldTarget::Arg(ArgTarget {
            command: name,
            pointer,
        }) => {
            let Some(cmd) = command(s.m, name) else {
                return out.push(
                    bad(
                        at,
                        "commandUnknown",
                        format!("{name:?} is not one of the plugin's commands"),
                    )
                    .with("command", name.as_str()),
                );
            };
            let Some(node) = arg_node(cmd.args.as_value(), pointer) else {
                return out.push(
                    bad(
                        at,
                        "argPointer",
                        format!("{pointer:?} names no argument of {name}"),
                    )
                    .with("command", name.as_str())
                    .with("pointer", pointer.as_str()),
                );
            };
            let (reason, message) = if !kind_fits(i, node) {
                (
                    "fieldKind",
                    format!("the field's kind is not {name}{pointer}'s type"),
                )
            } else if !range_fits(i, node) {
                (
                    "fieldRange",
                    format!("the field admits values {name}{pointer}'s schema does not"),
                )
            } else {
                return;
            };
            return out.push(
                bad(at, reason, message)
                    .with("command", name.as_str())
                    .with("pointer", pointer.as_str()),
            );
        }
    };
    if !ok {
        out.push(bad(
            at,
            "fieldTarget",
            format!("a field's target is {what}"),
        ));
    }
}

pub(super) fn element(e: &Element, at: &str, s: Scope, out: &mut Vec<Invalid>) {
    let child = |k: &str| format!("{at}/{k}");
    match e {
        Element::Section {
            title, children, ..
        } => {
            if let Some(t) = title {
                text(t, &child("title"), false, s, out);
            }
            children_of(children, at, s, out);
        }
        Element::Row { children, .. } => children_of(children, at, s, out),
        Element::Text { text: t, .. } => text(t, &child("text"), true, s, out),
        Element::List {
            items, item, empty, ..
        } => {
            bind(items, &child("items"), false, s, out);
            element(item, &child("item"), Scope { item: true, ..s }, out);
            if let Some(e) = empty {
                element(e, &child("empty"), s, out);
            }
        }
        Element::Field {
            input: i, bind: t, ..
        } => {
            input(i, &child("input"), out);
            target(t, i, &child("bind"), s, out);
        }
        Element::Button {
            command: c, url, ..
        } => match (c, url) {
            (Some(c), None) => call(c, &child("command"), s, out),
            (None, Some(u)) if !link_ok(u, &origins(s.m)) => out.push(
                bad(
                    &child("url"),
                    "linkOrigin",
                    format!("{u:?} is not a fixed https URL under one of the plugin's net origins"),
                )
                .with("origins", json!(origins(s.m))),
            ),
            (None, Some(_)) => {}
            _ => out.push(bad(
                at,
                "buttonTarget",
                "a button runs a command or opens a URL, exactly one",
            )),
        },
        Element::Progress { value, .. } | Element::Meter { value, .. } => {
            bind(value, &child("value"), true, s, out)
        }
        Element::Thumb { reference, .. } => match reference {
            ThumbRef::Bind(b) => bind(b, &child("ref"), false, s, out),
            ThumbRef::Literal(r) if !thumb_ok(r) => out.push(bad(
                &child("ref"),
                "thumbRef",
                format!("{r:?} is not an asset id or an artifact reference (never a URL or path)"),
            )),
            ThumbRef::Literal(_) => {}
        },
        Element::Empty { text: t } => {
            if let Some(t) = t {
                text(t, &child("text"), false, s, out);
            }
        }
        Element::Drop {
            accept, command: c, ..
        } => {
            if accept.is_empty() {
                out.push(bad(
                    &child("accept"),
                    "dropAccept",
                    "a drop accepts at least one kind of id",
                ));
            }
            call(c, &child("command"), s, out);
        }
        Element::View(_) => {
            return out.push(
                bad(
                    at,
                    "reserved",
                    "the view element is reserved until shader views (8H)",
                )
                .with("name", "view"),
            );
        }
    }
    when(e.when(), &child("when"), out);
}

fn children_of(children: &[Element], at: &str, s: Scope, out: &mut Vec<Invalid>) {
    for (i, c) in children.iter().enumerate() {
        element(c, &format!("{at}/children/{i}"), s, out);
    }
}

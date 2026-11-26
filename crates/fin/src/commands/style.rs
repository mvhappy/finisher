//! `fin style add|set|remove|ls` (plan 4C Task 24). Styles are the built-in presets
//! (`preset:<name>`) plus project styles `st<n>`; `add` binds `$style`, starting from `--from`
//! (a preset or a style) or the default style, with `--set p=v` paths of the style scope
//! (`fin schema param --scope style`). Like every write that may need fonts, these plan their
//! pins through `fonts.plan` (the `Builder`). `ls` reads the project and works offline.
//!
//! `--from @pub/pack:<name>` (plan 8A Task 12c) copies a caption style an enabled content pack
//! contributes: the server's `plugin.content.get` answers the style (without `id`), and the
//! copy is a `style.add` from the default style whose `set` holds every style path of the
//! registry (`params::specs()`, scope `Style`) the pack's style has a value for, read with
//! `get_style`, with the pack's own `safeArea` (else its zone's in the catalogue) and the
//! `origin` it came from; `--set` paths apply on top. The project keeps a copy, so it renders
//! the same after the pack is disabled or removed. `--from preset:<name>` copies the built-in
//! the same way (arch D48, #316: `fin_core::compose::copy_of`), so a later release that
//! retunes it changes nothing here; `add` always makes a new style.
//!
//! `set <st> safeZone <name>` sets the catalogue's zone: its v1 name, then its area
//! (`compose::apply_zone`); `set <st> safeArea <w>x<h>:<top>,<right>,<bottom>,<left>` sets a
//! custom area (`style.setSafeArea`), and `set <st> safeArea --reset` clears it.

use clap::{Args, Subcommand};
use fin_core::captions::presets::presets;
use fin_core::layout::style_key;

use fin_core::compose::{apply_zone, copy_of, copy_of_style};
use fin_core::params::ScopeOf;
use fin_core::{
    CaptionStyle, CoreError, Op, Project, SafeArea, StyleAdd, StyleRemove, StyleSet,
    StyleSetSafeArea,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::param::parse_sets;
use super::track::{SetArgs, set_value};
use super::{Builder, Globals, target_branch};
use crate::backend::Backend;
use crate::output::{internal, usage};

#[derive(Debug, Clone, Subcommand, Serialize)]
#[serde(untagged)]
pub enum StyleCmd {
    Add(AddArgs),
    Set(SetArgs),
    Remove(RemoveArgs),
    Ls,
}

/// Add a project style; binds $style.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddArgs {
    #[arg(long, value_name = "s")]
    pub name: String,
    /// A preset (`preset:bold`), a project style, or an enabled content pack's style
    /// (`@pub/pack:<name>`) to start from (default: the default style).
    #[arg(long, value_name = "style")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// `path=value` of the style scope, e.g. `text.size=72px`.
    #[arg(long = "set", value_name = "p=v", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<String>,
}

/// Remove an unused project style (STYLE_IN_USE lists its users).
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveArgs {
    #[arg(value_name = "stN")]
    pub style: String,
}

pub fn name(cmd: &StyleCmd) -> &'static str {
    match cmd {
        StyleCmd::Add(_) => "style.add",
        StyleCmd::Set(_) => "style.set",
        StyleCmd::Remove(_) => "style.remove",
        StyleCmd::Ls => "style.ls",
    }
}

pub fn plan(b: &mut Builder<'_>, cmd: &StyleCmd, suffix: &str) -> Result<Value, CoreError> {
    let rate = b.work.rate;
    match cmd {
        StyleCmd::Add(a) => {
            let own = parse_sets(&ScopeOf::Style, &a.set, rate)?;
            let id = super::builder::suffixed("$style", suffix);
            let (op, pack) = match a.from.as_deref() {
                Some(f) if f.starts_with('@') => {
                    let (style, pack) = pack_style(b.backend, f)?;
                    (copy_of_style(&style, f)?.add(&id, &a.name, own), Some(pack))
                }
                Some(f) if f.starts_with(fin_core::captions::PRESET_PREFIX) => {
                    (copy_of(f)?.add(&id, &a.name, own), None)
                }
                other => {
                    // The reference as given: `push` maps a placeholder an earlier line bound
                    // for its working copy, and the commit binds it (#670).
                    let add = StyleAdd {
                        id: id.clone(),
                        name: a.name.clone(),
                        from: other.map(str::to_owned),
                        set: own,
                        safe_area: None,
                        origin: None,
                    };
                    (add, None)
                }
            };
            let (set, area, origin) = (op.set.clone(), op.safe_area.clone(), op.origin.clone());
            b.push(Op::StyleAdd(op))?;
            let font = fin_core::captions::style_of(&b.work, &b.id(&id)).map(style_key);
            let mut echo = json!({ "style": id, "name": a.name, "from": a.from, "set": set,
                                   "safeArea": area, "origin": origin, "font": font });
            if let Some(pack) = pack {
                echo["pack"] = pack;
            }
            Ok(echo)
        }
        StyleCmd::Set(a) => {
            let ops = set_ops(a, rate)?;
            for op in ops {
                b.push(op)?;
            }
            let style = fin_core::captions::style_of(&b.work, &b.id(&a.target));
            let area = style.and_then(|s| s.safe_area.clone());
            let font = style.map(style_key);
            let value = match a.path.as_str() {
                SAFE_AREA => a.value.as_ref().map(|v| json!(v)),
                _ => set_value(ScopeOf::Style, a, rate)?.map(|v| json!(v)),
            };
            Ok(
                json!({ "style": a.target, "path": a.path, "value": value, "safeArea": area,
                       "font": font }),
            )
        }
        StyleCmd::Remove(a) => {
            b.push(Op::StyleRemove(StyleRemove {
                style: a.style.clone(),
            }))?;
            Ok(json!({ "style": a.style }))
        }
        StyleCmd::Ls => Err(usage(
            "style ls is not a write",
            json!({ "command": "style.ls" }),
            "run fin style ls on its own",
        )),
    }
}

/// The path `fin style set` takes for a custom area; not a registry path.
const SAFE_AREA: &str = "safeArea";

/// The ops of `fin style set`: a zone through `compose::apply_zone` (its v1 name, then its
/// catalogue area), an area as `style.setSafeArea`, any other path as one `style.set`.
fn set_ops(a: &SetArgs, rate: fin_core::Rational) -> Result<Vec<Op>, CoreError> {
    match (a.path.as_str(), &a.value, a.reset) {
        (SAFE_AREA, Some(v), false) => Ok(vec![
            StyleSetSafeArea {
                style: a.target.clone(),
                area: Some(parse_area(v)?),
            }
            .into(),
        ]),
        (SAFE_AREA, None, true) => Ok(vec![
            StyleSetSafeArea {
                style: a.target.clone(),
                area: None,
            }
            .into(),
        ]),
        (SAFE_AREA, _, _) => Err(super::track::value_or_reset(&a.path)),
        ("safeZone", Some(name), false)
            if fin_core::captions::presets::safe_zone(name).is_some() =>
        {
            apply_zone(&a.target, name)
        }
        _ => Ok(vec![Op::StyleSet(StyleSet {
            style: a.target.clone(),
            path: a.path.clone(),
            value: set_value(ScopeOf::Style, a, rate)?,
        })]),
    }
}

/// `<width>x<height>:<top>,<right>,<bottom>,<left>` (px, whole numbers) as an area; its bounds
/// are the op's to judge.
fn parse_area(text: &str) -> Result<SafeArea, CoreError> {
    let bad = || {
        usage(
            format!("safeArea {text:?} is not <width>x<height>:<top>,<right>,<bottom>,<left>"),
            json!({ "path": SAFE_AREA, "value": text }),
            "write the reference size and the insets in px, e.g. 1080x1920:200,100,400,100",
        )
    };
    let (size, insets) = text.split_once(':').ok_or_else(bad)?;
    let (w, h) = size.split_once('x').ok_or_else(bad)?;
    let n: Vec<u32> = [w, h]
        .into_iter()
        .chain(insets.split(','))
        .map(|x| x.trim().parse::<u32>().map_err(|_| bad()))
        .collect::<Result<_, _>>()?;
    let [width, height, top, right, bottom, left] = n[..] else {
        return Err(bad());
    };
    Ok(SafeArea {
        zone: None,
        width,
        height,
        top,
        bottom,
        left,
        right,
    })
}

/// The caption style `from` (`@pub/pack:<name>`) names, as the server answers it, and
/// `{id, version, name}` of what was copied.
fn pack_style(backend: &dyn Backend, from: &str) -> Result<(CaptionStyle, Value), CoreError> {
    // The one `@pub/pack:name` grammar (`fin_plugin_api::ContentRef`), shared with the server.
    let r = fin_plugin_api::content_ref::ContentRef::parse(from).map_err(|e| {
        usage(
            format!("--from {from:?} names no style of a pack: {e}"),
            json!({ "from": from, "reason": e.reason() }),
            "write a pack's style as --from @publisher/pack:<name> (fin plugin info <id> lists them)",
        )
    })?;
    let (id, name) = (r.id.to_string(), r.name);
    let (id, name) = (id.as_str(), name.as_str());
    let answer = backend.server_call(
        "plugin.content.get",
        json!({ "id": id, "kind": "captionStyle", "name": name }),
    )?;
    let unexpected = |why: String| {
        internal(
            format!("plugin.content.get answered a style fin cannot read: {why}"),
            json!({ "id": id, "name": name }),
        )
        .with_fix("update fin and finisherd to the same version")
    };
    let bytes =
        serde_json::to_vec(&answer["captionStyle"]).map_err(|e| unexpected(e.to_string()))?;
    // The server checked the file; this is the same check, so nothing outside the model or
    // the registry's ranges reaches the op.
    let style = fin_core::captions::parse_style_file(&bytes).map_err(unexpected)?;
    // The copy is named by `--name`; the pack's own name stays in `pack`.
    let pack = json!({ "id": answer["id"], "version": answer["version"], "name": answer["name"] });
    Ok((style, pack))
}

/// One style, compactly: id, name, font key (and whether the project pins it), size, safe
/// zone (and a copied area), line limits, where it was copied from; `users` for a project
/// style.
fn line(project: &Project, s: &CaptionStyle, users: bool) -> Value {
    let key = style_key(s);
    let mut v = json!({
        "id": s.id, "name": s.name, "font": key,
        "pinned": project.fonts.pins.contains_key(&key),
        "size": s.text.size, "safeZone": s.safe_zone,
        "maxChars": s.max_chars, "maxLines": s.max_lines,
    });
    if let Some(area) = &s.safe_area {
        v["safeArea"] = json!(area);
    }
    if let Some(origin) = &s.origin {
        v["origin"] = json!(origin);
    }
    if users {
        let captions: Vec<String> = project
            .timelines
            .iter()
            .flat_map(|tl| tl.tracks.iter().flat_map(|t| t.items.iter()))
            .filter(
                |i| matches!(&i.body, fin_core::ItemBody::Caption { block } if block.style == s.id),
            )
            .map(|i| i.id.clone())
            .collect();
        v["captions"] = json!(captions);
    }
    v
}

/// `fin style ls`: the presets and the project's styles.
pub fn ls(backend: &dyn Backend, globals: &Globals) -> Result<Value, CoreError> {
    let branch = target_branch(backend, globals)?;
    let snap = backend.snapshot(&branch)?;
    let p = &snap.project;
    let presets: Vec<Value> = presets().iter().map(|s| line(p, s, false)).collect();
    let styles: Vec<Value> = p.styles.values().map(|s| line(p, s, true)).collect();
    let doc = json!({ "rev": snap.rev, "presets": presets, "styles": styles });
    Ok(crate::seen::saw(backend, &branch, &snap, doc))
}

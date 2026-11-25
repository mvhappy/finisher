//! `fin transition set|remove`: transitions at cuts, centred on the cut (plan 4C Decision 22).
//! `set` also crossfades the cut's touching link partners (`compose::transition_with_links`;
//! `--no-linked` opts out) and updates a transition a cut already has instead of refusing
//! `TRANSITION_EXISTS`. `--kind` takes any kind name (arch D47): a pack's
//! `@publisher/name:kind` is refused by the op (`INVALID_OP {reason: notYet}`) until 8H pins
//! packs, and `--set p=v` gives it parameters (built-ins take none).

use clap::{Args, Subcommand};
use fin_core::compose::transition_with_links;
use std::collections::BTreeMap;

use fin_core::{
    CoreError, Curve, Op, ParamValue, TrackKind, TransitionKind, TransitionKindName,
    TransitionRemove,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Builder;
use super::builder::rename_json;
use super::item::closed_arg;
use crate::addr;

#[derive(Debug, Clone, Subcommand, Serialize)]
#[serde(untagged)]
pub enum TransitionCmd {
    Set(SetArgs),
    Remove(RemoveArgs),
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Set the transition at the cut between two touching items (outgoing first); binds
/// $transition (and $transition2… for link partners).
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SetArgs {
    #[arg(long, value_names = ["a", "b"], num_args = 2, required = true)]
    pub between: Vec<String>,
    /// "dissolve" (video) or "crossfade" (audio); default: the cut's transition's kind, else by
    /// the track's kind; or a pack's
    /// "@publisher/name:kind" (refused until plugin packs can be pinned).
    #[arg(long, value_name = "dissolve|crossfade|@p/n:kind")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<TransitionKindName>,
    /// `param=value` of a pack kind (built-ins take none): a number, `true`/`false`, `[x,y]`,
    /// or text.
    #[arg(long = "set", value_name = "p=v", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<String>,
    /// Length, centred on the cut.
    #[arg(long, value_name = "time")]
    pub dur: String,
    /// "linear" (default) or "equalPower".
    #[arg(long, value_name = "linear|equalPower")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<CurveArg>,
    /// Leave the link partners' cuts alone.
    #[arg(long = "no-linked")]
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_linked: bool,
}

closed_arg!(
    /// A transition's `--curve`.
    CurveArg("curve") { Linear = "linear", EqualPower = "equalPower" }
);

/// Take a transition off its track.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveArgs {
    #[arg(value_name = "trN")]
    pub transition: String,
}

pub fn name(cmd: &TransitionCmd) -> &'static str {
    match cmd {
        TransitionCmd::Set(_) => "transition.set",
        TransitionCmd::Remove(_) => "transition.remove",
    }
}

pub fn plan(b: &mut Builder<'_>, cmd: &TransitionCmd, suffix: &str) -> Result<Value, CoreError> {
    match cmd {
        TransitionCmd::Set(a) => plan_set(b, a, suffix),
        TransitionCmd::Remove(a) => {
            b.push(Op::TransitionRemove(TransitionRemove {
                transition: a.transition.clone(),
            }))?;
            Ok(json!({ "transition": a.transition }))
        }
    }
}

fn plan_set(b: &mut Builder<'_>, a: &SetArgs, suffix: &str) -> Result<Value, CoreError> {
    let out = b.id(&a.between[0]);
    let inc = b.id(&a.between[1]);
    let (tl, track, _) = addr::item(&b.work, &out)?;
    // No `--kind`: the cut's transition keeps its kind (a pack's is then the op's `notYet`, not
    // silently a dissolve); a new one takes the track's built-in. With no `--set` either it
    // keeps its params too, so a built-in holding some is the op's `notYet` (as a linked
    // partner `keeps` it), never silently stripped.
    let existing = track
        .transitions
        .iter()
        .find(|t| t.between[0] == out && t.between[1] == inc);
    let kind = match (&a.kind, existing) {
        (Some(k), _) => k.clone(),
        (None, Some(t)) => t.kind.clone(),
        (None, None) if track.kind == TrackKind::Audio => TransitionKind::Crossfade.into(),
        (None, None) => TransitionKind::Dissolve.into(),
    };
    let params = match existing {
        Some(t) if a.kind.is_none() && a.set.is_empty() => t.params.clone(),
        _ => parse_params(&a.set)?,
    };
    let curve_arg = a.curve.unwrap_or(CurveArg::Linear);
    let curve = match curve_arg {
        CurveArg::Linear => Curve::Linear,
        CurveArg::EqualPower => Curve::EqualPower,
    };
    let duration = addr::time_at(tl.rate, "dur", &a.dur)?;
    let mut composed = transition_with_links(
        &b.work,
        &out,
        &inc,
        kind.clone(),
        duration,
        curve,
        !a.no_linked,
    )?;
    // The parameters are the asked transition's, not its link partners'.
    if let Some(Op::TransitionSet(first)) = composed.ops.first_mut() {
        first.params = params.clone();
    }
    // A cut that has a transition gets it updated (its literal id), not a second one.
    let mut updated = Vec::new();
    for op in &mut composed.ops {
        let Op::TransitionSet(set) = op else { continue };
        let existing = addr::track(&b.work, &set.track).ok().and_then(|(_, t)| {
            t.transitions
                .iter()
                .find(|x| x.between == set.between)
                .map(|x| x.id.clone())
        });
        if let Some(id) = existing {
            updated.push(json!({ "placeholder": set.id, "id": id }));
            set.id = id;
        }
    }
    let names = b.push_composed(composed.ops, suffix)?;
    let mut echo = composed.echo;
    for u in &updated {
        let (Some(p), Some(id)) = (u["placeholder"].as_str(), u["id"].as_str()) else {
            continue;
        };
        if let Some(list) = echo["transitions"].as_array_mut() {
            for t in list.iter_mut().filter(|t| t["id"] == p) {
                t["id"] = json!(id);
                t["updated"] = json!(true);
            }
        }
    }
    rename_json(&mut echo, &names);
    let mut resolved = json!({
        "between": a.between, "kind": kind, "duration": duration,
        "curve": curve_arg.name(),
    });
    if !params.is_empty() {
        resolved["params"] = json!(params);
    }
    super::clip::merge_echo(&mut resolved, echo);
    Ok(resolved)
}

/// `--set p=v` of a transition: no spec types them until 8H pins packs, so a value reads as
/// JSON (a number, `true`/`false`, `[x,y]`, `{"asset":id}`) and as text otherwise. A value
/// that looks numeric (a sign, a digit or `.digit` first, or `nan`/`inf`) reads as a number
/// (`.5`, `+2` too), and one that is no finite number (`1e999`, `NaN`, `4k`) is a usage error,
/// not text: a typo never stores a string where a number was meant (`"4k"`, quoted, is text).
fn parse_params(sets: &[String]) -> Result<BTreeMap<String, ParamValue>, CoreError> {
    let mut out = BTreeMap::new();
    for entry in sets {
        let Some((name, value)) = entry.split_once('=') else {
            return Err(crate::output::usage(
                format!("--set {entry:?} is not name=value"),
                json!({ "set": entry }),
                "write each parameter as --set <name>=<value>, e.g. --set angle=45",
            ));
        };
        let number = || value.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        let v = match serde_json::from_str::<ParamValue>(value) {
            Ok(v) => v,
            Err(_) if looks_numeric(value) => {
                let Some(x) = number() else {
                    return Err(crate::output::usage(
                        format!("--set {name}={value}: {value:?} is not a finite number"),
                        json!({ "set": entry }),
                        "write a finite number (e.g. 45 or 0.5), or quote text as JSON (\"4k\")",
                    ));
                };
                ParamValue::Number(x)
            }
            Err(_) => ParamValue::Text(value.to_string()),
        };
        out.insert(name.to_string(), v);
    }
    Ok(out)
}

/// Whether `value` reads as an attempt at a number: an optional sign, then a digit or a `.`
/// and a digit, or `nan`/`inf`/`infinity` in any case.
fn looks_numeric(value: &str) -> bool {
    let v = value.trim();
    let v = v.strip_prefix(['+', '-']).unwrap_or(v);
    let mut c = v.chars();
    let digit_first = match c.next() {
        Some(d) if d.is_ascii_digit() => true,
        Some('.') => c.next().is_some_and(|d| d.is_ascii_digit()),
        _ => false,
    };
    digit_first || ["nan", "inf", "infinity"].contains(&v.to_ascii_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review #49 follow-up: an unknown kind or curve is an error naming the field, never a
    /// silent default.
    #[test]
    fn unknown_kinds_and_curves_are_refused() {
        let args = |extra: Value| {
            let mut a = json!({ "between": ["c1", "c2"], "dur": "1s" });
            a.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value::<SetArgs>(a)
        };
        let e = args(json!({ "curve": "equalpower" }))
            .unwrap_err()
            .to_string();
        assert!(e.contains("curve") && e.contains("equalPower"), "{e}");
        // Any kind name parses (a pack's is refused by the op until 8H); others do not.
        let e = args(json!({ "kind": "Wipe!" })).unwrap_err().to_string();
        assert!(e.contains("kind name") && e.contains("@<publisher>"), "{e}");
        let ok = args(json!({ "kind": "crossfade", "curve": "equalPower" })).unwrap();
        assert_eq!(json!(ok)["curve"], "equalPower");
        let pack = args(json!({ "kind": "@acme/fx:wipe", "set": ["angle=45"] })).unwrap();
        assert_eq!(json!(pack)["kind"], "@acme/fx:wipe");
    }

    /// Arch D47: `--set` values read as JSON, else as text.
    #[test]
    fn set_values_read_as_json_or_text() {
        let p = parse_params(&[
            "angle=45".into(),
            "soft=true".into(),
            "at=[0.5,0.25]".into(),
            "label=hello".into(),
        ])
        .unwrap();
        assert_eq!(
            json!(p),
            json!({ "angle": 45.0, "at": [0.5, 0.25], "label": "hello", "soft": true })
        );
        assert_eq!(parse_params(&["angle".into()]).unwrap_err().code, "USAGE");
    }

    /// Re-check: numeric-looking input that is no finite number is a usage error, never
    /// stored as text; other text, and quoted text, still is.
    #[test]
    fn set_values_that_look_numeric_must_be_finite() {
        for bad in [
            "1e999",
            "-1e999",
            "NaN",
            "nan",
            "inf",
            "-Infinity",
            "4k",
            ".5x",
            "1.2.3",
        ] {
            let e = parse_params(&[format!("angle={bad}")]).unwrap_err();
            assert_eq!(e.code, "USAGE", "{bad}: {e:?}");
        }
        let p = parse_params(&[
            "a=-0.5".into(),
            "b=.5".into(),
            "f=+2".into(),
            "c=\"4k\"".into(),
            "d=north".into(),
            "e=1e3".into(),
        ])
        .unwrap();
        assert_eq!(
            json!(p),
            json!({ "a": -0.5, "b": 0.5, "c": "4k", "d": "north", "e": 1000.0, "f": 2.0 })
        );
    }
}

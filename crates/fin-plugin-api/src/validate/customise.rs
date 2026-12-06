//! The customisation contributions (8I plan Task 2), each checked once the host consumes its
//! kind (until then `content` refuses it):
//! - `settings` (first-class §3.12): keys unique and in the grammar, the scope non-empty and
//!   each layer once, the bounds on the types they belong to, the default of its type and
//!   within them; a `secretRef` is refused until 8G types `secrets` (`secretsUnavailable`) and
//!   is never project-scoped; at most [`MAX_SETTINGS`] entries whose worst-case resolved object
//!   fits [`MAX_SETTINGS_BYTES`] ([`settings_worst_case`], 8I Decision 6);
//! - `profiles` (§4.7) and `suggestions` (§3.5): `values` name only kernel keys of class V, not
//!   `profiles.active` and not the pack's own settings (those are its defaults), each of its
//!   key's shape; `names` only alias kinds, each alias of its kind's shape; a profile's name is a
//!   content name, once in the pack, and its plugin filter is `only` xor `except` of
//!   `@publisher/*` or plugin ids.
//!
//! Titles and descriptions are message keys, checked by `messages`.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{Invalid, ValidateCtx};
use crate::content_ref::is_content_name;
use crate::contribution::{ContributionKind, consumable};
use crate::customise::{PrecedenceClass, alias_kind, check_alias, check_value, kernel_key};
use crate::manifest::{
    CustomiseNames, CustomiseValues, Manifest, PluginFilter, PluginId, SettingContribution,
    SettingScope, SettingType,
};

/// The most settings one plugin declares.
pub const MAX_SETTINGS: usize = 64;
/// The bound on a plugin's resolved settings object in `PluginContext.settings` (§6.4).
pub const MAX_SETTINGS_BYTES: usize = 64 * 1024;
/// The longest `maxLength` a `string` setting declares.
pub const MAX_SETTING_STRING: u32 = 1024;
const MAX_SETTING_KEY_BYTES: usize = 64;
/// The longest JSON an `int` or `number` value takes (`-0.0000` and 17 digits, or
/// `-1.2345678901234567e-308`), and a `bool`.
const NUMBER_WORST: usize = 24;
/// The largest `int` magnitude a bound or default may have: JSON readers in JavaScript hold
/// integers exactly only up to 2^53 − 1, and the check compares exactly within it.
const MAX_SAFE_INT: i64 = (1 << 53) - 1;
const BOOL_WORST: usize = 5;

/// The key `profiles.active`, which only a person sets.
const PROFILES_ACTIVE: &str = "profiles.active";

fn escaped_len(s: &str) -> usize {
    serde_json::to_string(s).map_or(0, |e| e.len())
}

/// A string of `chars` characters at its longest in JSON: each escapes to at most 6 bytes.
fn worst_string(chars: u32) -> usize {
    6 * chars as usize + 2
}

fn worst_value(s: &SettingContribution) -> usize {
    match s.value_type {
        SettingType::Bool => BOOL_WORST,
        SettingType::Int | SettingType::Number => NUMBER_WORST,
        SettingType::String | SettingType::SecretRef => {
            worst_string(s.max_length.unwrap_or(MAX_SETTING_STRING))
        }
        SettingType::Enum => s
            .values
            .iter()
            .flatten()
            .map(|v| escaped_len(v))
            .max()
            .unwrap_or(2),
    }
}

/// The largest canonical JSON the resolved settings object of `list` can be (8I Decision 6):
/// `2 + Σ (escaped key + 3 + worst value) + (n − 1)`, the key's 3 being its two quotes and the
/// colon ([`escaped_len`] counts the quotes already).
pub fn settings_worst_case(list: &[SettingContribution]) -> usize {
    let entries: usize = list
        .iter()
        .map(|s| escaped_len(&s.key) + 1 + worst_value(s))
        .sum();
    2 + entries + list.len().saturating_sub(1)
}

/// A JSON pointer token for `s`.
fn token(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

pub(super) fn check(m: &Manifest, ctx: &ValidateCtx, out: &mut Vec<Invalid>) {
    let eaten = consumable(&ctx.features);
    let c = &m.contributes;
    if let Some(list) = &c.settings
        && eaten.contains(&ContributionKind::Settings)
    {
        settings(list, out);
    }
    let own: BTreeSet<String> = c
        .settings
        .iter()
        .flatten()
        // A setting is `<plugin id>:<key>`; its bare key may name a kernel key it does not own.
        .map(|s| format!("{}:{}", m.id, s.key))
        .collect();
    if let Some(list) = &c.profiles
        && eaten.contains(&ContributionKind::Profiles)
    {
        let mut names = BTreeSet::new();
        for (i, p) in list.iter().enumerate() {
            let base = format!("/contributes/profiles/{i}");
            if !is_content_name(&p.name) {
                out.push(Invalid::manifest(
                    &format!("{base}/name"),
                    "profileName",
                    format!(
                        "{:?} is not a profile name ([a-z0-9][a-z0-9-]{{0,63}})",
                        p.name
                    ),
                ));
            } else if !names.insert(p.name.as_str()) {
                out.push(
                    Invalid::manifest(
                        &format!("{base}/name"),
                        "duplicateProfile",
                        format!("profile {} is listed twice", p.name),
                    )
                    .with("name", p.name.clone()),
                );
            }
            fragment(&base, p.values.as_ref(), p.names.as_ref(), &own, out);
            if let Some(f) = &p.plugins {
                filter(&format!("{base}/plugins"), f, out);
            }
        }
    }
    if let Some(list) = &c.suggestions
        && eaten.contains(&ContributionKind::Suggestions)
    {
        for (i, s) in list.iter().enumerate() {
            let base = format!("/contributes/suggestions/{i}");
            fragment(&base, s.values.as_ref(), s.names.as_ref(), &own, out);
        }
    }
}

fn settings(list: &[SettingContribution], out: &mut Vec<Invalid>) {
    if list.len() > MAX_SETTINGS {
        out.push(
            Invalid::manifest(
                "/contributes/settings",
                "settingsTooMany",
                format!("{} settings; at most {MAX_SETTINGS}", list.len()),
            )
            .with("count", list.len())
            .with("max", MAX_SETTINGS),
        );
    }
    let mut keys = BTreeSet::new();
    for (i, s) in list.iter().enumerate() {
        let base = format!("/contributes/settings/{i}");
        let key_ok = super::messages::key_ok(&s.key) && s.key.len() <= MAX_SETTING_KEY_BYTES;
        if !key_ok {
            out.push(Invalid::manifest(
                &format!("{base}/key"),
                "settingKey",
                format!(
                    "{:?} is not a setting key ([a-z][A-Za-z0-9]* segments joined by `.`, at most {MAX_SETTING_KEY_BYTES} bytes)",
                    s.key
                ),
            ));
        } else if !keys.insert(s.key.as_str()) {
            out.push(
                Invalid::manifest(
                    &format!("{base}/key"),
                    "duplicateSetting",
                    format!("setting {} is listed twice", s.key),
                )
                .with("key", s.key.clone()),
            );
        }
        let scopes: BTreeSet<SettingScope> = s.scope.iter().copied().collect();
        if s.scope.is_empty() || scopes.len() != s.scope.len() {
            out.push(Invalid::manifest(
                &format!("{base}/scope"),
                "settingScope",
                "a setting's scope lists one or more of server, user and project, each once",
            ));
        }
        if s.value_type == SettingType::SecretRef {
            out.push(Invalid::manifest(
                &format!("{base}/type"),
                "secretsUnavailable",
                "a secretRef setting names a declared secret; this host has no `secrets` yet",
            ));
            if scopes.contains(&SettingScope::Project) {
                out.push(Invalid::manifest(
                    &format!("{base}/scope"),
                    "secretRefProjectScope",
                    "a project file may never choose a secret: a secretRef is not project-scoped",
                ));
            }
        }
        match bounds(s) {
            Err(why) => out.push(
                Invalid::manifest(&base, "settingBounds", format!("setting {}: {why}", s.key))
                    .with("key", s.key.clone()),
            ),
            Ok(()) => {
                if let Err(why) = default_ok(s) {
                    out.push(
                        Invalid::manifest(
                            &format!("{base}/default"),
                            "settingDefault",
                            format!("setting {}: the default {why}", s.key),
                        )
                        .with("key", s.key.clone()),
                    );
                }
            }
        }
    }
    let worst = settings_worst_case(list);
    if worst > MAX_SETTINGS_BYTES {
        out.push(
            Invalid::manifest(
                "/contributes/settings",
                "settingsTooLarge",
                format!(
                    "the settings can resolve to {worst} bytes of JSON; at most {MAX_SETTINGS_BYTES}"
                ),
            )
            .with("worstCase", worst)
            .with("max", MAX_SETTINGS_BYTES),
        );
    }
}

/// Whether the bounds are on the type they belong to, the type's own are there, and they are
/// in order.
fn bounds(s: &SettingContribution) -> Result<(), String> {
    let range = s.min.is_some() || s.max.is_some();
    let misplaced = |field: &str| Err(format!("a {:?} setting has no {field}", s.value_type));
    match s.value_type {
        SettingType::Int | SettingType::Number => {
            if s.max_length.is_some() {
                return misplaced("maxLength");
            }
            if s.values.is_some() {
                return misplaced("values");
            }
            for b in [s.min, s.max].into_iter().flatten() {
                let integral = b.fract() == 0.0;
                if !b.is_finite() || (s.value_type == SettingType::Int && !integral) {
                    return Err(format!("bound {b} is not a {:?}", s.value_type));
                }
                if s.value_type == SettingType::Int && b.abs() > MAX_SAFE_INT as f64 {
                    return Err(format!("bound {b} is beyond ±(2^53 − 1)"));
                }
            }
            if let (Some(lo), Some(hi)) = (s.min, s.max)
                && lo > hi
            {
                return Err(format!("min {lo} is above max {hi}"));
            }
            Ok(())
        }
        _ if range => misplaced("min or max"),
        SettingType::String => {
            if s.values.is_some() {
                return misplaced("values");
            }
            match s.max_length {
                Some(n) if (1..=MAX_SETTING_STRING).contains(&n) => Ok(()),
                _ => Err(format!(
                    "a string setting has a maxLength of 1 to {MAX_SETTING_STRING}"
                )),
            }
        }
        SettingType::Enum => {
            if s.max_length.is_some() {
                return misplaced("maxLength");
            }
            let values = s.values.as_deref().unwrap_or_default();
            let set: BTreeSet<&String> = values.iter().collect();
            if values.is_empty() || set.len() != values.len() {
                return Err("an enum setting lists its values, each once".into());
            }
            Ok(())
        }
        SettingType::Bool | SettingType::SecretRef => {
            if s.max_length.is_some() {
                return misplaced("maxLength");
            }
            if s.values.is_some() {
                return misplaced("values");
            }
            Ok(())
        }
    }
}

/// Whether the default is of the setting's type and within its bounds.
fn default_ok(s: &SettingContribution) -> Result<(), String> {
    let d = &s.default;
    let in_range = |x: f64| {
        let lo = s.min.is_none_or(|lo| x >= lo);
        let hi = s.max.is_none_or(|hi| x <= hi);
        if lo && hi {
            Ok(())
        } else {
            Err(format!("{x} is outside its bounds"))
        }
    };
    match s.value_type {
        SettingType::Bool if d.is_boolean() => Ok(()),
        // Exact: a safe integer and the bounds (integral, within it) convert to f64 unrounded.
        SettingType::Int => match d.as_i64() {
            Some(x) if x.abs() <= MAX_SAFE_INT => in_range(x as f64),
            Some(_) => Err(format!("{d} is beyond ±(2^53 − 1)")),
            None if d.is_u64() => Err(format!("{d} is beyond ±(2^53 − 1)")),
            None => Err(format!("{d} is not a Int")),
        },
        SettingType::Number if d.is_number() => in_range(d.as_f64().unwrap_or_default()),
        SettingType::String => match d.as_str() {
            Some(v) if v.chars().count() <= s.max_length.unwrap_or(0) as usize => Ok(()),
            Some(_) => Err("is longer than maxLength".into()),
            None => Err("is not a string".into()),
        },
        SettingType::Enum => match d.as_str() {
            Some(v) if s.values.iter().flatten().any(|x| x == v) => Ok(()),
            _ => Err("is not one of values".into()),
        },
        SettingType::SecretRef if d.as_str().is_some_and(|v| !v.is_empty()) => Ok(()),
        t => Err(format!("{d} is not a {t:?}")),
    }
}

/// A profile's or suggestion's `values` and `names`.
fn fragment(
    base: &str,
    values: Option<&CustomiseValues>,
    names: Option<&CustomiseNames>,
    own: &BTreeSet<String>,
    out: &mut Vec<Invalid>,
) {
    for (key, value) in values.into_iter().flatten() {
        let path = format!("{base}/values/{}", token(key));
        let row = kernel_key(key);
        let (reason, message) = if own.contains(key) {
            (
                "ownSettingKey",
                format!("{key} is the pack's own setting: its default is set in settings"),
            )
        } else if key == PROFILES_ACTIVE {
            (
                "profilesActive",
                "profiles.active is a person's switch; a profile or suggestion cannot set it"
                    .to_string(),
            )
        } else if row.is_some_and(|r| r.personal) {
            (
                "personalKey",
                format!("{key} is a person's own; a profile or suggestion cannot set it"),
            )
        } else if row.is_none_or(|r| r.class != PrecedenceClass::V) {
            (
                "customiseValueKey",
                format!("{key} is not a kernel value key"),
            )
        } else if let Err(p) = check_value(key, value) {
            out.push(
                Invalid::manifest(&path, "customiseValue", format!("{key}: {}", p.reason()))
                    .with("key", key.clone())
                    .with("problem", p.reason()),
            );
            continue;
        } else {
            continue;
        };
        out.push(Invalid::manifest(&path, reason, message).with("key", key.clone()));
    }
    for (kind, aliases) in names.into_iter().flatten() {
        let kind_path = format!("{base}/names/{}", token(kind));
        let Some(k) = alias_kind(kind) else {
            out.push(
                Invalid::manifest(
                    &kind_path,
                    "customiseNameKind",
                    format!("{kind} is not an alias kind"),
                )
                .with("kind", kind.clone()),
            );
            continue;
        };
        for (short, target) in aliases {
            if let Err(p) = check_alias(k, short, &Value::String(target.clone())) {
                out.push(Invalid::new(
                    "PLUGIN_MANIFEST_INVALID",
                    format!("names.{kind}.{short}: {}", p.reason()),
                    json!({
                        "path": format!("{kind_path}/{}", token(short)),
                        "reason": "customiseName",
                        "kind": kind,
                        "short": short,
                        "problem": p.reason(),
                    }),
                ));
            }
        }
    }
}

/// `@publisher/*` or a plugin id.
fn glob_ok(g: &str) -> bool {
    match g.strip_suffix("/*") {
        // Any valid name stands in for `*`, so the publisher is checked by the id grammar.
        Some(publisher) => PluginId::parse(&format!("{publisher}/xx")).is_ok(),
        None => PluginId::parse(g).is_ok(),
    }
}

fn filter(path: &str, f: &PluginFilter, out: &mut Vec<Invalid>) {
    let lists = [("only", &f.only), ("except", &f.except)];
    if lists.iter().filter(|(_, l)| l.is_some()).count() != 1 {
        out.push(Invalid::manifest(
            path,
            "pluginFilter",
            "a profile's plugins is either only or except",
        ));
    }
    for (field, list) in lists {
        for (j, g) in list.iter().flatten().enumerate() {
            if !glob_ok(g) {
                out.push(
                    Invalid::manifest(
                        &format!("{path}/{field}/{j}"),
                        "pluginGlob",
                        format!("{g:?} is neither @<publisher>/* nor a plugin id"),
                    )
                    .with("glob", g.clone()),
                );
            }
        }
    }
}

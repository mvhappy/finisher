//! A shader entry's parameter as a manifest writes it, and the `fin-core` [`ParamSpec`] a pin
//! stores for it (plan 8H Decisions 1 and 2): `{name, type, min?, max?, values?, kinds?,
//! default?, animatable?, unit?}`. The type is read as text so a type outside the pack subset is
//! `paramType`, not a schema error. Each parameter is one `vec4f` slot of binding 0, in
//! declaration order (stage ABI 1). No `fin-core` type is public here (the SDK makes none
//! reachable): a default is a [`PackParamValue`], and the spec is built inside the crate.

use std::borrow::Cow;
use std::collections::BTreeSet;

use fin_core::model::ParamValue;
use fin_core::params::{DefaultValue, ParamSpec, ParamType, Scope};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::PinnedRole;

/// The longest parameter name, in bytes (`fin-core`'s structural limit for kind parameters).
pub const MAX_PACK_PARAM_NAME_BYTES: usize = 64;

/// The name no pack effect parameter may take: `fin-core`'s switch of every effect.
pub const RESERVED_PARAM: &str = "enabled";

/// A bound: a number's, or a `vec2`'s per component.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PackParamBound {
    Number(f64),
    Vec2([f64; 2]),
}

/// A parameter's default as a manifest writes it. A mirror of `fin-core`'s `ParamValue`: the
/// same variants and wire form, kept equal by the exhaustive crate-private conversions below (a
/// new variant on either side does not compile) and `pack_param_value_*`. They are methods, not
/// `From` impls: a trait impl is public and would name `fin_core` in the API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PackParamValue {
    Bool(bool),
    Number(f64),
    Vec2([f64; 2]),
    Text(String),
    Asset { asset: String },
}

impl PackParamValue {
    /// `fin-core`'s value.
    pub(crate) fn to_core(&self) -> ParamValue {
        match self {
            PackParamValue::Bool(b) => ParamValue::Bool(*b),
            PackParamValue::Number(x) => ParamValue::Number(*x),
            PackParamValue::Vec2(v) => ParamValue::Vec2(*v),
            PackParamValue::Text(s) => ParamValue::Text(s.clone()),
            PackParamValue::Asset { asset } => ParamValue::Asset {
                asset: asset.clone(),
            },
        }
    }

    /// The mirror of `fin-core`'s value; only the tests call it, but it is compiled everywhere so
    /// a new `fin-core` variant fails the build.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn from_core(v: ParamValue) -> Self {
        match v {
            ParamValue::Bool(b) => PackParamValue::Bool(b),
            ParamValue::Number(x) => PackParamValue::Number(x),
            ParamValue::Vec2(v) => PackParamValue::Vec2(v),
            ParamValue::Text(s) => PackParamValue::Text(s),
            ParamValue::Asset { asset } => PackParamValue::Asset { asset },
        }
    }
}

/// One parameter of a pack effect, transition or generator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackParam {
    /// 1 to 64 bytes, no `.`, `#` or control character, not `enabled` in an effect; unique in the entry.
    pub name: String,
    /// `number`, `bool`, `enum`, `color`, `vec2` or `assetRef` (the pack subset).
    #[serde(rename = "type")]
    pub ty: String,
    /// A `number`'s or `vec2`'s inclusive bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<PackParamBound>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<PackParamBound>,
    /// An `enum`'s values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<String>>,
    /// An `assetRef`'s asset kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
    /// Required for every type but `assetRef`, which has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<PackParamValue>,
    /// Whether keyframes may animate it: `true` for `number`, `color` and `vec2` when absent,
    /// `false` otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animatable: Option<bool>,
    /// A unit shown beside the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// Why a [`PackParam`] does not make a spec: `PLUGIN_MANIFEST_INVALID`'s `reason` and the
/// message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackParamError {
    pub reason: &'static str,
    pub message: String,
}

fn err(reason: &'static str, message: impl Into<String>) -> PackParamError {
    PackParamError {
        reason,
        message: message.into(),
    }
}

/// Whether `name` is a parameter name for a pack kind of `role` (`fin-core`'s parameter name
/// rule, less an effect's `enabled`).
pub fn pack_param_name_ok(name: &str, role: PinnedRole) -> bool {
    (1..=MAX_PACK_PARAM_NAME_BYTES).contains(&name.len())
        && !name.contains(['.', '#'])
        && !name.chars().any(char::is_control)
        && !(role == PinnedRole::Effect && name == RESERVED_PARAM)
}

impl PackParam {
    /// The spec a pin stores for qualified pack kind `kind` (`<kind>.<name>`, scoped to it),
    /// after the name, type, bounds and default checks; `fin-core`'s `check_pack_spec` last.
    /// Crate-private: a `fin-core` [`ParamSpec`] is not part of the plugin API.
    pub(crate) fn to_spec(
        &self,
        kind: &str,
        role: PinnedRole,
    ) -> Result<ParamSpec, PackParamError> {
        if !pack_param_name_ok(&self.name, role) {
            return Err(err(
                "paramName",
                format!(
                    "{:?} is not a parameter name: 1 to {MAX_PACK_PARAM_NAME_BYTES} bytes, no \
                     '.', '#' or control character, and an effect's not {RESERVED_PARAM:?}",
                    self.name
                ),
            ));
        }
        let (ty, fix) = self.param_type()?;
        let animatable = self.animatable.unwrap_or(matches!(
            ty,
            ParamType::Number { .. } | ParamType::Color | ParamType::Vec2 { .. }
        ));
        let spec = ParamSpec {
            path: Cow::Owned(format!("{kind}.{}", self.name)),
            scope: Scope::Effect {
                kind: Cow::Owned(kind.to_string()),
            },
            ty,
            animatable,
            default: DefaultValue::None,
            unit: self.unit.clone().map(Cow::Owned),
            fix: Cow::Owned(fix),
        };
        let spec = ParamSpec {
            default: self.default_value(&spec)?,
            ..spec
        };
        fin_core::params::lookup::check_pack_spec(kind, role.to_core(), &spec).map_err(|e| {
            let reason = match e.details.get("reason").and_then(|r| r.as_str()) {
                Some("paramScope") => "paramScope",
                Some("paramName" | "paramReserved") => "paramName",
                _ => "paramType",
            };
            err(reason, e.message)
        })?;
        Ok(spec)
    }

    fn no_extra(&self, allowed: &[&str]) -> Result<(), PackParamError> {
        let present = [
            ("min", self.min.is_some()),
            ("max", self.max.is_some()),
            ("values", self.values.is_some()),
            ("kinds", self.kinds.is_some()),
        ];
        match present
            .iter()
            .find(|(k, there)| *there && !allowed.contains(k))
        {
            Some((k, _)) => Err(err(
                "paramBounds",
                format!("{}: a {} parameter has no `{k}`", self.name, self.ty),
            )),
            None => Ok(()),
        }
    }

    fn param_type(&self) -> Result<(ParamType, String), PackParamError> {
        let bounds = |what: &str| err("paramBounds", format!("{}: {what}", self.name));
        Ok(match self.ty.as_str() {
            "number" => {
                self.no_extra(&["min", "max"])?;
                let (Some(PackParamBound::Number(min)), Some(PackParamBound::Number(max))) =
                    (self.min, self.max)
                else {
                    return Err(bounds("a number has a numeric `min` and `max`"));
                };
                if !(min.is_finite() && max.is_finite() && min <= max) {
                    return Err(bounds("`min` and `max` are finite, `min` ≤ `max`"));
                }
                (
                    ParamType::Number { min, max },
                    "use a value from {min} to {max}".into(),
                )
            }
            "vec2" => {
                self.no_extra(&["min", "max"])?;
                let (Some(PackParamBound::Vec2(min)), Some(PackParamBound::Vec2(max))) =
                    (self.min, self.max)
                else {
                    return Err(bounds("a vec2 has `min` and `max` of two numbers each"));
                };
                if !(0..2).all(|i| min[i].is_finite() && max[i].is_finite() && min[i] <= max[i]) {
                    return Err(bounds(
                        "`min` and `max` are finite, `min` ≤ `max` per component",
                    ));
                }
                (
                    ParamType::Vec2 { min, max },
                    "use values from {min} to {max}".into(),
                )
            }
            "bool" => {
                self.no_extra(&[])?;
                (ParamType::Bool, "use true or false".into())
            }
            "color" => {
                self.no_extra(&[])?;
                (ParamType::Color, "use a colour #rrggbb or #rrggbbaa".into())
            }
            "enum" => {
                self.no_extra(&["values"])?;
                let values = self.values.clone().unwrap_or_default();
                let distinct: BTreeSet<&String> = values.iter().collect();
                if values.is_empty() || distinct.len() != values.len() {
                    return Err(bounds("an enum lists one or more distinct `values`"));
                }
                let fix = format!("use one of {}", values.join(", "));
                (
                    ParamType::Enum {
                        values: Cow::Owned(values.into_iter().map(Cow::Owned).collect()),
                    },
                    fix,
                )
            }
            "assetRef" => {
                self.no_extra(&["kinds"])?;
                let kinds = self.kinds.clone().unwrap_or_default();
                if kinds.is_empty() {
                    return Err(bounds("an assetRef lists its asset `kinds`"));
                }
                let fix = format!("use an asset of kind {}", kinds.join(" or "));
                (
                    ParamType::AssetRef {
                        kinds: Cow::Owned(kinds.into_iter().map(Cow::Owned).collect()),
                    },
                    fix,
                )
            }
            other => {
                return Err(err(
                    "paramType",
                    format!(
                        "{}: type {other:?} is not a pack parameter type (number, bool, enum, \
                         color, vec2, assetRef)",
                        self.name
                    ),
                ));
            }
        })
    }

    /// The default, checked against the spec's shape and range by `fin-core`.
    fn default_value(&self, spec: &ParamSpec) -> Result<DefaultValue, PackParamError> {
        let asset = matches!(spec.ty, ParamType::AssetRef { .. });
        let bad = |what: String| err("paramDefault", format!("{}: {what}", self.name));
        let Some(value) = &self.default else {
            return if asset {
                Ok(DefaultValue::None)
            } else {
                Err(bad("a default is required".into()))
            };
        };
        if asset {
            return Err(bad("an assetRef has no default".into()));
        }
        let value = value.to_core();
        fin_core::params::validate(spec, &value).map_err(|e| bad(e.message))?;
        Ok(match value {
            ParamValue::Bool(b) => DefaultValue::Bool(b),
            ParamValue::Number(x) => DefaultValue::Number(x),
            ParamValue::Vec2(v) => DefaultValue::Vec2(v),
            ParamValue::Text(s) => DefaultValue::Text(Cow::Owned(s)),
            ParamValue::Asset { .. } => unreachable!("an asset default was refused"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn pack_param_value_has_the_wire_form_of_fin_cores_param_value() {
        for v in [
            ParamValue::Bool(true),
            ParamValue::Number(1.5),
            ParamValue::Vec2([-1.0, 0.25]),
            ParamValue::Text("#336699ff".into()),
            ParamValue::Asset { asset: "a1".into() },
        ] {
            let wire = serde_json::to_value(&v).unwrap();
            let mirror = PackParamValue::from_core(v.clone());
            assert_eq!(serde_json::to_value(&mirror).unwrap(), wire);
            let back: PackParamValue = serde_json::from_value(wire).unwrap();
            assert_eq!(back, mirror);
            assert_eq!(mirror.to_core(), v);
        }
    }

    #[test]
    fn pack_params_become_owned_specs() {
        let params: Vec<PackParam> = serde_json::from_value(json!([
            { "name": "amount", "type": "number", "min": 0.0, "max": 2.0, "default": 1.0, "unit": "x" },
            { "name": "tint", "type": "color", "default": "#ffffff" },
            { "name": "mode", "type": "enum", "values": ["soft", "hard"], "default": "soft" },
            { "name": "offset", "type": "vec2", "min": [-1.0, -1.0], "max": [1.0, 1.0], "default": [0.0, 0.0] },
            { "name": "on", "type": "bool", "default": true },
            { "name": "matte", "type": "assetRef", "kinds": ["matte"] }
        ]))
        .unwrap();
        let specs: Vec<_> = params
            .iter()
            .map(|p| p.to_spec("@acme/looks:glow", PinnedRole::Effect).unwrap())
            .collect();
        assert_eq!(specs[0].path, "@acme/looks:glow.amount");
        assert_eq!(
            specs[0].scope,
            Scope::Effect {
                kind: "@acme/looks:glow".into()
            }
        );
        assert_eq!(specs[0].ty, ParamType::Number { min: 0.0, max: 2.0 });
        assert_eq!(specs[0].unit.as_deref(), Some("x"));
        assert!(specs[0].animatable && specs[1].animatable && specs[3].animatable);
        assert!(!specs[2].animatable && !specs[4].animatable && !specs[5].animatable);
        assert_eq!(
            serde_json::to_value(&specs[5]).unwrap()["default"],
            Value::Null
        );
    }
}

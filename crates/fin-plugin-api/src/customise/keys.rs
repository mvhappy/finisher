//! The kernel key table (first-class spec §4.3, 8I plan Task 1): the closed list of keys a
//! customisation layer may set outside a plugin's own `settings`, each with its type, its
//! precedence class, whether a project file may set it, whether an agent may read it, whether it
//! is guarded, its default and the batch that reads it. A key not in the table is listed
//! `ignored` on read and refused on write (8I Decision 4).

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::names::{
    AliasKind, Capability, ValueProblem, check_alias_target, check_model_id, check_ref,
    is_short_name,
};

/// The three kinds of precedence (§4.3). A kernel key is a value; named definitions and
/// authority are not keys, but the class is part of every customisable thing's schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema)]
pub enum PrecedenceClass {
    /// Values and presentation: the strongest layer that sets it wins, key by key; `managed` may lock.
    V,
    /// Named definitions: never overridden; only an unqualified name is resolved (§4.4).
    N,
    /// Authority: no precedence; the most restrictive applies.
    A,
}

/// What a key's value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(tag = "shape", rename_all = "camelCase")]
pub enum KeyValueType {
    /// One definition of a kind, by qualified id or bare name ([`check_ref`]).
    Ref { of: AliasKind },
    /// An ordered list of definitions of a kind, each once.
    RefList { of: AliasKind },
    /// A provider for the key's capability: a ref of kind `provider`, or for `generate:<modality>`
    /// a `{provider, model}` pair, since a call names a model from the provider's catalogue (§4.5).
    Provider,
}

/// A parameter of a key name: the row stands for one key per value of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum KeyParam {
    /// `<capability>`, from the closed list [`super::CAPABILITY_PATTERNS`].
    Capability,
}

/// A key's default in the `kernel` layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum KeyDefault {
    /// No kernel value: the consumer makes its built-in choice (for `defaults.export.template`,
    /// `fin render`'s pick by shape; for a provider, the bundled one, §4.5).
    Unset,
    /// One name.
    Name(&'static str),
    /// A list of names.
    List(&'static [&'static str]),
}

impl KeyDefault {
    /// The default as a layer value would hold it (`Unset` is `null`).
    pub fn to_json(self) -> Value {
        match self {
            KeyDefault::Unset => Value::Null,
            KeyDefault::Name(n) => Value::from(n),
            KeyDefault::List(l) => Value::from(l.to_vec()),
        }
    }
}

/// One kernel key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KernelKey {
    /// Its name; a parameterised row ends with its parameter's placeholder (`.<capability>`).
    pub name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub param: Option<KeyParam>,
    #[serde(rename = "type")]
    pub value_type: KeyValueType,
    pub class: PrecedenceClass,
    /// Whether a trusted project file may set it (§4.3).
    pub project_settable: bool,
    /// Whether a non-human caller of `customise.get` sees it (§4.8).
    pub agent_visible: bool,
    /// Whether it is guarded (§4.3): never project-settable, watched for edits outside
    /// `customise.set` (§4.2) and pinned where §4.7 says.
    pub guarded: bool,
    pub default: KeyDefault,
    /// The batch that reads it.
    pub consumer: &'static str,
}

const fn key(
    name: &'static str,
    value_type: KeyValueType,
    project_settable: bool,
    agent_visible: bool,
    guarded: bool,
    default: KeyDefault,
    consumer: &'static str,
) -> KernelKey {
    KernelKey {
        name,
        param: None,
        value_type,
        class: PrecedenceClass::V,
        project_settable,
        agent_visible,
        guarded,
        default,
        consumer,
    }
}

const fn of(kind: AliasKind) -> KeyValueType {
    KeyValueType::Ref { of: kind }
}

/// The table, sorted by name (v1, 8I plan Task 1). Defaults are all `Unset` except
/// `profiles.active`, which is the empty list.
pub const KERNEL_KEYS: &[KernelKey] = &[
    key(
        "defaults.agent.role",
        of(AliasKind::Role),
        false,
        false,
        true,
        KeyDefault::Unset,
        "8J",
    ),
    key(
        "defaults.captions.style",
        of(AliasKind::CaptionStyle),
        true,
        true,
        false,
        KeyDefault::Unset,
        "8I (Task 16)",
    ),
    key(
        "defaults.export.template",
        of(AliasKind::FormatTemplate),
        true,
        true,
        false,
        KeyDefault::Unset,
        "8I (Task 16)",
    ),
    KernelKey {
        param: Some(KeyParam::Capability),
        ..key(
            "defaults.provider.<capability>",
            KeyValueType::Provider,
            false,
            true,
            true,
            KeyDefault::Unset,
            "8I for transcribe:<language> (Task 16); 8G for generate:<modality>",
        )
    },
    key(
        "defaults.qa.profile",
        of(AliasKind::QaProfile),
        false,
        true,
        true,
        KeyDefault::Unset,
        "sub-project 10",
    ),
    key(
        "profiles.active",
        KeyValueType::RefList {
            of: AliasKind::Profile,
        },
        false,
        false,
        true,
        KeyDefault::List(&[]),
        "8I (Task 13)",
    ),
    key(
        "ui.keymap",
        of(AliasKind::Keymap),
        false,
        false,
        true,
        KeyDefault::Unset,
        "8K (pinned by 8I Task 13)",
    ),
    key(
        "ui.layout",
        of(AliasKind::Layout),
        true,
        false,
        false,
        KeyDefault::Unset,
        "8K / sub-project 9",
    ),
    key(
        "ui.theme",
        of(AliasKind::Theme),
        true,
        false,
        false,
        KeyDefault::Unset,
        "8K / sub-project 9",
    ),
];

const CAPABILITY_PLACEHOLDER: &str = "<capability>";

/// The capability a `defaults.provider.<capability>` key names, if `name` is one.
pub fn key_capability(name: &str) -> Option<Capability> {
    KERNEL_KEYS
        .iter()
        .filter(|k| k.param == Some(KeyParam::Capability))
        .find_map(|k| {
            let prefix = k.name.strip_suffix(CAPABILITY_PLACEHOLDER)?;
            Capability::parse(name.strip_prefix(prefix)?)
        })
}

/// The kernel key `name` is, if any: an exact row, or a parameterised row whose parameter is in
/// its closed list.
pub fn kernel_key(name: &str) -> Option<&'static KernelKey> {
    KERNEL_KEYS.iter().find(|k| match k.param {
        None => k.name == name,
        Some(KeyParam::Capability) => k
            .name
            .strip_suffix(CAPABILITY_PLACEHOLDER)
            .and_then(|prefix| name.strip_prefix(prefix))
            .and_then(Capability::parse)
            .is_some(),
    })
}

fn as_str(v: &Value) -> Result<&str, ValueProblem> {
    v.as_str().ok_or(ValueProblem::NotString)
}

/// Whether `value` is what kernel key `key` takes. Shape only: whether a ref resolves is the
/// name resolver's question, and whether a layer may set the key is the layer's.
pub fn check_value(key: &str, value: &Value) -> Result<(), ValueProblem> {
    let row = kernel_key(key).ok_or(ValueProblem::KeyUnknown)?;
    match row.value_type {
        KeyValueType::Ref { of } => check_ref(of, as_str(value)?),
        KeyValueType::RefList { of } => {
            let list = value.as_array().ok_or(ValueProblem::NotList)?;
            let mut seen = BTreeSet::new();
            for item in list {
                let s = as_str(item)?;
                check_ref(of, s)?;
                if !seen.insert(s) {
                    return Err(ValueProblem::Duplicate);
                }
            }
            Ok(())
        }
        // A provider is named by its qualified contribution id, never a bare name: no kernel
        // provider exists and bundled ones are qualified (8I Task 8, decided 2026-12-02).
        KeyValueType::Provider => {
            let takes_model = key_capability(key).is_some_and(|c| c.takes_model());
            if !takes_model {
                return check_alias_target(AliasKind::Provider, as_str(value)?);
            }
            let pair = value.as_object().ok_or(ValueProblem::NotObject)?;
            if pair.len() != 2 {
                return Err(ValueProblem::Field);
            }
            let (Some(provider), Some(model)) = (pair.get("provider"), pair.get("model")) else {
                return Err(ValueProblem::Field);
            };
            check_alias_target(AliasKind::Provider, as_str(provider)?)?;
            check_model_id(as_str(model)?)
        }
    }
}

/// Whether `names.<kind>.<short> = target` is an alias of the right shape: a short name to a
/// qualified id of that kind.
pub fn check_alias(kind: AliasKind, short: &str, target: &Value) -> Result<(), ValueProblem> {
    if !is_short_name(short) {
        return Err(ValueProblem::ShortName);
    }
    check_alias_target(kind, as_str(target)?)
}

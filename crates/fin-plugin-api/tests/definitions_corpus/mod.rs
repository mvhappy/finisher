//! The refusal corpus (`fixtures/definitions-refused.json`) and the bundled role and prompt
//! files, shared by `definitions_role.rs` and `definitions_saved_prompt.rs`.
#![allow(dead_code)]

use std::collections::BTreeMap;

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Role,
    Prompt,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Role => "role",
            Kind::Prompt => "prompt",
        }
    }
}

pub struct Case {
    pub label: String,
    pub text: String,
    pub field: String,
    pub reason: String,
}

fn table() -> Value {
    let path = format!(
        "{}/tests/fixtures/definitions-refused.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// `base` with `patch` applied at the top level: a key set, `null` removes it.
pub fn patched(base: &Value, patch: &Value) -> Value {
    let mut out = base.as_object().unwrap().clone();
    for (k, v) in patch.as_object().unwrap() {
        if v.is_null() {
            out.remove(k);
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

/// The kind's valid base document with `patch` applied, as text.
pub fn with_patch(kind: Kind, patch: Value) -> String {
    patched(&table()["base"][kind.key()], &patch).to_string()
}

pub fn cases(kind: Kind) -> Vec<Case> {
    let t = table();
    t["cases"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, c)| c["kind"] == kind.key())
        .map(|(i, c)| {
            let text = match c.get("text") {
                Some(Value::String(s)) => s.clone(),
                _ => patched(&t["base"][kind.key()], &c["patch"]).to_string(),
            };
            Case {
                label: format!("case {i} ({})", c["field"]),
                text,
                field: c["field"].as_str().unwrap().into(),
                reason: c["reason"].as_str().unwrap().into(),
            }
        })
        .collect()
}

/// The bundled pack `@finisher/agents`' `resources/plugins/bundled/agents/<dir>/*.json`, by file name.
pub fn bundled(dir: &str) -> BTreeMap<String, String> {
    let root = format!(
        "{}/../../resources/plugins/bundled/agents/{dir}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect()
}

/// `v` as JSON text with every object's members in reverse name order and spaces between
/// tokens: another spelling of the same value.
pub fn reversed_keys(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            keys.reverse();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{} : {}",
                        Value::String((*k).clone()),
                        reversed_keys(&m[k.as_str()])
                    )
                })
                .collect();
            format!("{{ {} }}", parts.join(" , "))
        }
        Value::Array(a) => format!(
            "[ {} ]",
            a.iter().map(reversed_keys).collect::<Vec<_>>().join(" , ")
        ),
        x => x.to_string(),
    }
}

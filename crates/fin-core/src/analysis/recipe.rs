//! The recipe an artifact is keyed by, its canonical JSON and its id (plan 8C Decision 1).
//!
//! The id is computed **by the host** before the job is submitted (it is the job's
//! `dedupeKey`); the recipe names everything that can change a result: the analyzer and its
//! version, the model SHA-256s, the resolved params (defaults included), the input fingerprint
//! and stream, the feed's recipe and versions with the decoder class, and the runtime class.
//! The input fingerprint is the asset record's `fingerprint` string (arch D40, #302): content
//! identity, never a path, a root or an mtime, so an id named by a committed op stays valid
//! wherever the file is; it changes only when the record's fingerprint does (a `blake3:` value
//! after a sampled collision, or a `legacy` asset's `fp1` converted to `fp2`).
//!
//! **Canonical JSON:** object keys sorted by the byte order of their UTF-8 (which is code
//! point order, **not** JCS's UTF-16 order) at every level, no whitespace, strings escaped as
//! `serde_json` writes them and **not Unicode-normalised** (`é` precomposed and decomposed are
//! different keys and values), integers only (a float anywhere in `params` is refused),
//! `models` sorted. The id is the first 16 lower-case hex digits of BLAKE3 over those bytes.
//! The writer sorts keys itself, so it does not depend on `serde_json`'s map order (a
//! `preserve_order` feature elsewhere in the build cannot move it).
//!
//! This is the one implementation: TypeScript (finisherd) gets canonical JSON and ids by
//! calling this code through `fin-node`, and never reimplements them.
//!
//! Callers [`Recipe::check`] a recipe before taking its id: an in-memory recipe can hold what
//! the canonical form refuses (a float in `params`, a bad model hash); debug builds assert it.

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};

use super::artifact::ArtifactRef;
use super::kind::ArtifactKind;
use super::language::canonical_language;
use crate::error::CoreError;

/// The runtime's provider class: part of the recipe, since GPU results differ (pl §8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RuntimeProvider")]
pub enum Provider {
    Cpu,
    Gpu,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Cpu => "cpu",
            Provider::Gpu => "gpu",
        }
    }
}

/// The audio (or frame) feed the analyzer read: 6C's `pcm16m` key and stage versions
/// (media §7.2: stage version `<recipe>.<RENDER_VERSION>.<AUDIO_VERSION>`) and the decoder
/// class that produced the samples. Shared with `fin-plugin-api`'s host calls.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedRef {
    pub recipe: String,
    pub recipe_version: u32,
    pub render_version: u32,
    pub audio_version: u32,
    pub decoder_class: String,
}

/// The portable part of a recipe: no fingerprint, no runtime class. fc §3.3's effect ABI 2
/// `artifact` mode stores it as an item's input; each machine re-derives the full recipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecipeSpec {
    /// The analyzer contribution's id.
    pub analyzer: String,
    /// The manifest's analyzer version (for `@finisher/speech`, `<semver>+s<SPEECH_VERSION>`).
    pub analyzer_version: String,
    /// The models' SHA-256s (64 lower-case hex digits each); a set: the canonical form sorts it.
    pub models: Vec<String>,
    /// The resolved params, defaults included: an object of integers, strings, booleans,
    /// arrays and objects (no floats).
    #[serde(deserialize_with = "integer_params")]
    pub params: Value,
}

/// Where the analyzed input came from on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecipeInput {
    /// The source's content fingerprint.
    pub fingerprint: String,
    /// The stream index within the source.
    pub stream: u32,
    /// The content language the analysis is forced to, in its canonical BCP 47 spelling
    /// ([`canonical_language`]); absent: the analyzer detects it. Left out of the canonical
    /// JSON when absent, so an id made without one is the id made before this field existed
    /// (8C Task 17-run, owner decision 2026-11-27).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub feed: FeedRef,
}

/// The inference runtime that ran the models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeClass {
    /// The ONNX Runtime version loaded.
    pub ort: String,
    pub provider: Provider,
}

/// Everything that can change an artifact's content (pl §8.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recipe {
    pub spec: RecipeSpec,
    pub input: RecipeInput,
    pub runtime: RuntimeClass,
}

fn integer_params<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    let v = Value::deserialize(d)?;
    let mut out = String::new();
    write(&v, &mut out, &mut String::new(), true)
        .map_err(|e| serde::de::Error::custom(e.message))?;
    Ok(v)
}

fn bad(field: &str, reason: &str, message: impl Into<String>) -> CoreError {
    CoreError::new("INVALID_REQUEST", message)
        .with_details(json!({"field": field, "reason": reason}))
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl RecipeSpec {
    /// The spec's canonical JSON (the portable form fc §3.3 stores). [`RecipeSpec::check`]
    /// first (debug builds assert it).
    pub fn canonical_json(&self) -> String {
        debug_assert!(
            self.check().is_ok(),
            "RecipeSpec::canonical_json: call check() first ({:?})",
            self.check()
        );
        let mut out = String::new();
        let _ = write(&self.value(), &mut out, &mut String::new(), false);
        out
    }

    fn value(&self) -> Value {
        let mut models = self.models.clone();
        models.sort();
        let mut m = Map::new();
        m.insert("analyzer".into(), Value::from(self.analyzer.as_str()));
        m.insert(
            "analyzerVersion".into(),
            Value::from(self.analyzer_version.as_str()),
        );
        m.insert("models".into(), Value::from(models));
        m.insert("params".into(), self.params.clone());
        Value::Object(m)
    }

    /// Refuses what the canonical form cannot carry: empty names, a model that is not a
    /// lower-case SHA-256 or appears twice, params that are not an object or hold a float.
    /// `INVALID_REQUEST {field, reason, path?}`.
    pub fn check(&self) -> Result<(), CoreError> {
        for (field, v) in [
            ("analyzer", &self.analyzer),
            ("analyzerVersion", &self.analyzer_version),
        ] {
            if v.is_empty() {
                return Err(bad(
                    field,
                    "empty",
                    format!("the recipe's {field} is empty"),
                ));
            }
        }
        let mut models: Vec<&str> = self.models.iter().map(String::as_str).collect();
        if let Some(m) = models.iter().find(|m| !is_sha256(m)) {
            return Err(bad(
                "models",
                "sha256",
                format!("model {m:?} is not a lower-case SHA-256"),
            ));
        }
        models.sort_unstable();
        if models.windows(2).any(|w| w[0] == w[1]) {
            return Err(bad("models", "duplicate", "a model is listed twice"));
        }
        if !self.params.is_object() {
            return Err(bad(
                "params",
                "paramsNotObject",
                "the recipe's params are not an object",
            ));
        }
        canonical_json(&self.params).map(|_| ())
    }
}

impl Recipe {
    /// The recipe's canonical JSON. Callers must [`Recipe::check`] the recipe first (debug
    /// builds assert it); unchecked, a float in `params` (refused by `check` and when a recipe
    /// is read from JSON) would be written in `serde_json`'s shortest form.
    pub fn canonical_json(&self) -> String {
        debug_assert!(
            self.check().is_ok(),
            "Recipe::canonical_json: call check() first ({:?})",
            self.check()
        );
        let feed = &self.input.feed;
        let mut f = Map::new();
        f.insert("recipe".into(), Value::from(feed.recipe.as_str()));
        f.insert("recipeVersion".into(), Value::from(feed.recipe_version));
        f.insert("renderVersion".into(), Value::from(feed.render_version));
        f.insert("audioVersion".into(), Value::from(feed.audio_version));
        f.insert(
            "decoderClass".into(),
            Value::from(feed.decoder_class.as_str()),
        );
        let mut input = Map::new();
        input.insert(
            "fingerprint".into(),
            Value::from(self.input.fingerprint.as_str()),
        );
        input.insert("stream".into(), Value::from(self.input.stream));
        if let Some(language) = &self.input.language {
            input.insert("language".into(), Value::from(language.as_str()));
        }
        input.insert("feed".into(), Value::Object(f));
        let mut runtime = Map::new();
        runtime.insert("ort".into(), Value::from(self.runtime.ort.as_str()));
        runtime.insert(
            "provider".into(),
            Value::from(self.runtime.provider.as_str()),
        );
        let mut m = Map::new();
        m.insert("spec".into(), self.spec.value());
        m.insert("input".into(), Value::Object(input));
        m.insert("runtime".into(), Value::Object(runtime));
        let mut out = String::new();
        let _ = write(&Value::Object(m), &mut out, &mut String::new(), false);
        out
    }

    /// The artifact this recipe makes: `ar:<kind>:<first 16 hex digits of BLAKE3>`. The kind is
    /// not hashed (one recipe makes one kind). [`Recipe::check`] first.
    pub fn artifact_ref(&self, kind: impl Into<ArtifactKind>) -> ArtifactRef {
        let hex = blake3::hash(self.canonical_json().as_bytes()).to_hex();
        ArtifactRef {
            kind: kind.into(),
            hex16: hex[..16].to_string(),
        }
    }

    /// [`RecipeSpec::check`] plus non-empty input and runtime names, and a language (when
    /// named) in its canonical spelling (`INVALID_REQUEST {field: input.language}`).
    pub fn check(&self) -> Result<(), CoreError> {
        self.spec.check()?;
        if let Some(language) = &self.input.language
            && canonical_language(language).ok().as_deref() != Some(language.as_str())
        {
            return Err(bad(
                "input.language",
                "language",
                format!("the recipe's language {language:?} is not a canonical BCP 47 tag"),
            ));
        }
        for (field, v) in [
            ("fingerprint", &self.input.fingerprint),
            ("feed.recipe", &self.input.feed.recipe),
            ("feed.decoderClass", &self.input.feed.decoder_class),
            ("runtime.ort", &self.runtime.ort),
        ] {
            if v.is_empty() {
                return Err(bad(
                    field,
                    "empty",
                    format!("the recipe's {field} is empty"),
                ));
            }
        }
        Ok(())
    }
}

/// Any JSON value in canonical form; refuses a float anywhere
/// (`INVALID_REQUEST {field: params, reason: float, path}`, `path` a JSON pointer).
pub fn canonical_json(v: &Value) -> Result<String, CoreError> {
    let mut out = String::new();
    write(v, &mut out, &mut String::new(), true)?;
    Ok(out)
}

fn pointer_push(path: &mut String, key: &str) {
    path.push('/');
    for c in key.chars() {
        match c {
            '~' => path.push_str("~0"),
            '/' => path.push_str("~1"),
            c => path.push(c),
        }
    }
}

fn write(v: &Value, out: &mut String, path: &mut String, strict: bool) -> Result<(), CoreError> {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if strict && !(n.is_i64() || n.is_u64()) {
                return Err(CoreError::new(
                    "INVALID_REQUEST",
                    format!("{n} at {path:?} is not an integer: recipes carry integers only"),
                )
                .with_details(json!({"field": "params", "reason": "float", "path": path})));
            }
            out.push_str(&n.to_string());
        }
        Value::String(s) => write_str(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let len = path.len();
                pointer_push(path, &i.to_string());
                write(x, out, path, strict)?;
                path.truncate(len);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort_unstable();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_str(k, out);
                out.push(':');
                let len = path.len();
                pointer_push(path, k);
                write(&m[k], out, path, strict)?;
                path.truncate(len);
            }
            out.push('}');
        }
    }
    Ok(())
}

/// A JSON string as `serde_json` escapes it: `"` and `\` escaped, `\b \f \n \r \t`, other
/// control characters as `\u00XX`, everything else literal UTF-8.
fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                out.push_str("\\u00");
                out.push(HEX[(c as usize) >> 4] as char);
                out.push(HEX[(c as usize) & 0xf] as char);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_escape_as_serde_json_does() {
        for s in [
            "plain",
            "q\"b\\",
            "\u{0}\u{1f}\u{7f}\n\t\r\u{8}\u{c}",
            "é ж 🎵",
            "\u{2028}",
        ] {
            let mut out = String::new();
            write_str(s, &mut out);
            assert_eq!(out, serde_json::to_string(s).unwrap(), "{s:?}");
        }
    }

    #[test]
    fn pointers_escape_tilde_and_slash() {
        let e = canonical_json(&json!({"a/b": {"~": 1.5}})).unwrap_err();
        assert_eq!(e.details["path"], "/a~1b/~0");
        let e = canonical_json(&json!({"a": [1, 2.5]})).unwrap_err();
        assert_eq!(e.details["path"], "/a/1");
    }
}

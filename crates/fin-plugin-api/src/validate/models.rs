//! Models (pl §4.1, §8.2, §18.2; plan 8C Decisions 9 and 10).
//!
//! - **The model licence gate** ([`licence_ok`]) accepts exactly pl §18.2's list. Its one
//!   source-dependent consequence sits in `validate`'s licence family, the existing licence-class
//!   row of fc §2.3: a bundled manifest with a model off the list is refused
//!   (`MODEL_LICENCE_REFUSED`); a registry or dev manifest is valid and its plan shows
//!   [`licence_warnings`] (`modelLicence {model, license}`). Non-commercial weights are refused
//!   from every source, as before.
//! - **A model is one file (`url`) or a file set (`files`)**, exactly one of them. A set's
//!   `sha256` is [`set_digest`] of its files and `bytes` their total, so a recipe's model hashes
//!   cover every file; each file is a plain, unique name (the name an ONNX graph references
//!   for its external data) with its own URL, SHA-256 and size.
//! - **A model's `languages`** (Task 29), when present: BCP 47 tags in fin-core's canonical
//!   spelling (`canonical_language`), each once, at least one (`modelLanguage`); within the
//!   `appliesTo.languages` of each analyzer that names it, when that list is non-empty
//!   (`modelLanguageOutside {languages, analyzer}`). A listed tag is a language range (RFC 4647
//!   §3.3.1 basic filtering, [`range_matches`]): `pt` serves `pt` and `pt-BR`, `pt-BR` only `pt-BR`
//!   and its longer tags; a model's tag lies within the analyzer's list when either matches the
//!   other. When any model an analyzer names lists languages, each language the analyzer offers
//!   is served by a model that lists it (`analyzerLanguageUncovered {languages, analyzer}`).

use std::collections::BTreeSet;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::Invalid;
use super::kind::{hex64, https_url};
use crate::manifest::{Manifest, ModelFile, RESERVED_DEVICE_NAMES};

/// Pl §18.2's model weight licences: anything else is refused for bundled plugins and flagged
/// elsewhere (OpenRAIL-style use clauses, Llama-style AUPs, NC, ND and SA terms are off it).
pub const MODEL_LICENCES: [&str; 6] = [
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "CC0-1.0",
    "CC-BY-4.0",
];

/// Whether a model's licence is on the list: one SPDX id, exactly (no expression).
pub fn licence_ok(spdx: &str) -> bool {
    MODEL_LICENCES.contains(&spdx)
}

/// A plan warning for a model off the list (registry and dev sources).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelLicenceWarning {
    /// `modelLicence`.
    pub code: &'static str,
    /// `{model, license}`.
    pub details: Value,
}

/// One `modelLicence {model, license}` per model whose licence is off the list, in manifest
/// order. Source-free: a bundled manifest with one never validates.
pub fn licence_warnings(m: &Manifest) -> Vec<ModelLicenceWarning> {
    m.models
        .iter()
        .filter(|x| !licence_ok(&x.license))
        .map(|x| ModelLicenceWarning {
            code: "modelLicence",
            details: json!({ "model": x.id, "license": x.license }),
        })
        .collect()
}

/// A file set's `(sha256, bytes)`: the SHA-256 (lower-case hex) of the canonical JSON of
/// `[{name, sha256, bytes}]` sorted by name (keys sorted, no whitespace), and the files' total
/// size, whatever the count: a set of one file is still its list's digest, so renaming the file
/// changes it (a single-file model is the `url` form, whose `sha256` is the file's own). The same
/// rule as the model lock's gate (`scripts/check-model-pins.mjs`, a `files`-form row), so a
/// manifest and its lock agree on every digest.
pub fn set_digest(files: &[ModelFile]) -> (String, u64) {
    let mut sorted: Vec<&ModelFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    let entries: Vec<Value> = sorted
        .iter()
        .map(|f| json!({ "bytes": f.bytes, "name": f.name, "sha256": f.sha256 }))
        .collect();
    // Keys sorted by fin-core's canonical writer, whatever serde_json's map order.
    let canonical = fin_core::analysis::canonical_json(&Value::Array(entries))
        .expect("names, hashes and sizes are canonical JSON");
    let hex = Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let total = sorted.iter().fold(0u64, |t, f| t.saturating_add(f.bytes));
    (hex, total)
}

/// `[A-Za-z0-9][A-Za-z0-9._-]{0,127}`, not a Windows device name (with or without an
/// extension) and not ending in `.`: a name every OS stores as written.
pub fn file_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    let stem = s.split('.').next().unwrap_or("");
    !b.is_empty()
        && b.len() <= 128
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|&c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && !s.ends_with('.')
        && !RESERVED_DEVICE_NAMES
            .iter()
            .any(|d| d.eq_ignore_ascii_case(stem))
}

/// RFC 4647 §3.3.1 basic filtering: `range` matches `tag` when they are equal or `tag` starts
/// with `range` and a `-`, ignoring case. The host's `model-choice.ts` `serves` is the same rule.
pub fn range_matches(range: &str, tag: &str) -> bool {
    let (r, t) = (range.as_bytes(), tag.as_bytes());
    t.len() >= r.len()
        && t[..r.len()].eq_ignore_ascii_case(r)
        && (t.len() == r.len() || t[r.len()] == b'-')
}

/// Whether `tag` is a language tag in fin-core's canonical spelling.
fn canonical_tag(tag: &str) -> bool {
    fin_core::analysis::canonical_language(tag).is_ok_and(|c| c == tag)
}

/// A model's `languages` (module docs).
fn languages(m: &Manifest, path: &str, model: &crate::manifest::ModelRef, out: &mut Vec<Invalid>) {
    let Some(list) = &model.languages else { return };
    let at = format!("{path}/languages");
    if list.is_empty()
        || !list.iter().all(|l| canonical_tag(l))
        || list.iter().collect::<BTreeSet<_>>().len() != list.len()
    {
        out.push(Invalid::manifest(
            &at,
            "modelLanguage",
            format!(
                "model {}: languages are BCP 47 tags in canonical form, each once, at least one (leave the key out for every language)",
                model.id
            ),
        ));
        return;
    }
    for a in m
        .contributes
        .analyzers
        .iter()
        .filter(|a| a.models.contains(&model.id))
    {
        let Some(allowed) = a.applies_to.languages.as_ref().filter(|l| !l.is_empty()) else {
            continue;
        };
        let outside: Vec<String> = list
            .iter()
            .filter(|l| {
                !allowed
                    .iter()
                    .any(|a| range_matches(a, l) || range_matches(l, a))
            })
            .cloned()
            .collect();
        if !outside.is_empty() {
            out.push(
                Invalid::manifest(
                    &at,
                    "modelLanguageOutside",
                    format!(
                        "model {}: analyzer {} covers no {}",
                        model.id,
                        a.id,
                        outside.join(", ")
                    ),
                )
                .with("languages", outside)
                .with("analyzer", a.id.clone()),
            );
            return;
        }
    }
}

/// Each analyzer's offered languages, each served by a model that lists it, when any of its
/// models lists languages (module docs).
fn covered(m: &Manifest, out: &mut Vec<Invalid>) {
    for (i, a) in m.contributes.analyzers.iter().enumerate() {
        let listing: Vec<&String> = m
            .models
            .iter()
            .filter(|x| a.models.contains(&x.id))
            .filter_map(|x| x.languages.as_ref())
            .flatten()
            .collect();
        let Some(offered) = a.applies_to.languages.as_ref() else {
            continue;
        };
        if listing.is_empty() {
            continue;
        }
        let uncovered: Vec<String> = offered
            .iter()
            .filter(|l| !listing.iter().any(|r| range_matches(r, l)))
            .cloned()
            .collect();
        if !uncovered.is_empty() {
            out.push(
                Invalid::manifest(
                    &format!("/contributes/analyzers/{i}/appliesTo/languages"),
                    "analyzerLanguageUncovered",
                    format!(
                        "analyzer {}: no model lists {}, so nothing would transcribe it",
                        a.id,
                        uncovered.join(", ")
                    ),
                )
                .with("languages", uncovered)
                .with("analyzer", a.id.clone()),
            );
        }
    }
}

/// Each model's source (`url` xor `files`) and, for a set, its files and digest; its languages.
pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    covered(m, out);
    for (i, model) in m.models.iter().enumerate() {
        let path = format!("/models/{i}");
        languages(m, &path, model, out);
        match (&model.url, &model.files) {
            (Some(url), None) => {
                if !https_url(url) {
                    out.push(bad(&path, "url", &model.id, "the URL is not https"));
                }
            }
            (None, Some(files)) => set(&path, &model.id, files, model, out),
            _ => out.push(Invalid::manifest(
                &path,
                "modelSource",
                format!("model {}: name exactly one of url and files", model.id),
            )),
        }
    }
}

fn bad(path: &str, field: &str, id: &str, why: &str) -> Invalid {
    Invalid::manifest(
        &format!("{path}/{field}"),
        "model",
        format!("model {id}: {why}"),
    )
}

fn set(
    path: &str,
    id: &str,
    files: &[ModelFile],
    model: &crate::manifest::ModelRef,
    out: &mut Vec<Invalid>,
) {
    if files.is_empty() {
        out.push(Invalid::manifest(
            &format!("{path}/files"),
            "modelFiles",
            format!("model {id}: a file set has at least one file"),
        ));
        return;
    }
    let mut names = BTreeSet::new();
    for (j, f) in files.iter().enumerate() {
        let fp = format!("{path}/files/{j}");
        if !file_name_ok(&f.name) {
            out.push(Invalid::manifest(
                &format!("{fp}/name"),
                "modelFileName",
                format!("model {id}: {:?} is not a plain file name", f.name),
            ));
        } else if !names.insert(f.name.to_ascii_lowercase()) {
            // Case-folded: two names that differ only in case are one file on macOS and Windows.
            out.push(Invalid::manifest(
                &format!("{fp}/name"),
                "duplicateModelFile",
                format!("model {id}: file {} is listed twice", f.name),
            ));
        }
        if !https_url(&f.url) {
            out.push(bad(&fp, "url", id, "the URL is not https"));
        }
        if !hex64(&f.sha256) {
            out.push(bad(&fp, "sha256", id, "sha256 is 64 lowercase hex digits"));
        }
        if f.bytes == 0 {
            out.push(bad(&fp, "bytes", id, "bytes is the file's size"));
        }
    }
    let (sha256, bytes) = set_digest(files);
    if model.sha256 != sha256 || model.bytes != bytes {
        out.push(
            Invalid::manifest(
                path,
                "modelSetDigest",
                format!(
                    "model {id}: a file set's sha256 is the SHA-256 of its files' canonical list and bytes their total"
                ),
            )
            .with("sha256", sha256)
            .with("bytes", bytes),
        );
    }
}

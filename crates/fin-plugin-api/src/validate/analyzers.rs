//! Analyzers (pl §4.2; plan 8C Task 4): ids, versions, the artifact format, inputs, the
//! params' schema and defaults, languages and media, resources, models and the library stage,
//! which artifact kinds it may make and read (#313), and a pack kind's `artifactSchema` (#451).
//!
//! Checked whenever a manifest lists analyzers, consumable or not, so a package is told every
//! problem at once; a host that does not consume the kind still refuses it by presence
//! (`content`), and a content pack with analyzers is refused by `kind`.

use std::collections::{BTreeMap, BTreeSet};

// BCP 47 content languages (RFC 5646 §2.1), such as `appliesTo.languages`: fin-core's one
// grammar, which `canonical_language` also answers in, so a manifest's tag and a request's
// canonical spelling compare equal (review B1 of 8C Task 17-run). UI message locales keep their
// own, narrower rule (`messages::locale_ok`). A private `use`: fin_core stays out of the SDK's
// reachable surface (fin-plugin-sdk `public_api`).
use fin_core::analysis::{
    ArtifactKind, BuiltinArtifactKind, TRANSCRIPT_KV, is_device_name, language_tag_ok,
};
use semver::Version;
use serde_json::Value;

use super::Invalid;
use crate::manifest::{
    AnalyzerContribution, AnalyzerInputs, MAX_ANALYZER_MEMORY_MIB, MAX_ANALYZER_THREADS, Manifest,
};
use crate::schema_subset::{SchemaSubset, validate_args};

/// The one feed recipe 8C serves: 6C's `pcm16m`, 16 kHz mono (Decision 15).
const AUDIO_RATE: u32 = 16_000;
const AUDIO_CHANNELS: u8 = 1;

/// `[a-z][a-z0-9-]{0,31}`.
fn id_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// A 5D stage name: `[a-z][a-zA-Z0-9.:-]{0,63}`.
fn stage_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_alphanumeric() || b".:-".contains(&c))
}

/// The newest format version this crate knows for a kind (`None`: not made yet, or a pack's
/// kind, whose format is the pack's).
fn known_kv(kind: &ArtifactKind) -> Option<u32> {
    match kind.builtin() {
        Some(BuiltinArtifactKind::Transcript) => Some(TRANSCRIPT_KV),
        _ => None,
    }
}

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    artifact_kinds(m, out);
    artifact_schemas(m, out);
    let declared: BTreeSet<&str> = m.models.iter().map(|x| x.id.as_str()).collect();
    let mut ids = BTreeSet::new();
    for (i, a) in m.contributes.analyzers.iter().enumerate() {
        let base = format!("/contributes/analyzers/{i}");
        let mut push = |field: &str, reason: &str, why: String| {
            out.push(Invalid::manifest(
                &format!("{base}{field}"),
                reason,
                format!("analyzer {}: {why}", a.id),
            ));
        };
        if !id_ok(&a.id) {
            push("/id", "analyzerId", "an id is [a-z][a-z0-9-]{0,31}".into());
        } else if !ids.insert(a.id.as_str()) {
            push("/id", "duplicateAnalyzer", "listed twice".into());
        }
        if Version::parse(&a.version).is_err() {
            push(
                "/version",
                "analyzerVersion",
                format!("{:?} is not semver", a.version),
            );
        }
        if a.kv == 0 || known_kv(&a.artifact).is_some_and(|k| a.kv > k) {
            push(
                "/kv",
                "analyzerKv",
                format!("{} kv {} is not one this host reads", a.artifact, a.kv),
            );
        }
        inputs(a, &mut push);
        params(a, &mut push);
        applies_to(a, &mut push);
        let r = a.resources;
        if !(1..=MAX_ANALYZER_MEMORY_MIB).contains(&r.memory_mib)
            || !(1..=MAX_ANALYZER_THREADS).contains(&r.threads)
        {
            push(
                "/resources",
                "analyzerResources",
                format!(
                    "memory is 1 to {MAX_ANALYZER_MEMORY_MIB} MiB and threads 1 to {MAX_ANALYZER_THREADS}"
                ),
            );
        }
        let mut used = BTreeSet::new();
        for (j, id) in a.models.iter().enumerate() {
            if !declared.contains(id.as_str()) || !used.insert(id.as_str()) {
                out.push(
                    Invalid::manifest(
                        &format!("{base}/models/{j}"),
                        "analyzerModel",
                        format!(
                            "analyzer {}: model {id} is not declared in models, or is listed twice",
                            a.id
                        ),
                    )
                    .with("model", id.clone()),
                );
            }
        }
        if let Some(s) = &a.stage {
            let names_ok = s.depends_on.iter().all(|d| stage_name_ok(d))
                && s.depends_on.iter().collect::<BTreeSet<_>>().len() == s.depends_on.len();
            if !s.library || !names_ok {
                out.push(Invalid::manifest(
                    &format!("{base}/stage"),
                    "analyzerStage",
                    format!(
                        "analyzer {}: a stage is a library stage whose dependsOn names stages, each once",
                        a.id
                    ),
                ));
            }
        }
    }
}

/// Each analyzer's kinds (#313 Decisions 1 and 8): a built-in is declarable by any code plugin;
/// a pack kind is the plugin's own (`artifactKindForeign` otherwise; reading another pack's kind
/// is refused too, for now: #452), its `<kind>` is no Windows device name
/// (`artifactKindReserved`), and the manifest's pack kinds are distinct under ASCII folding
/// (`artifactKindCase`), since each becomes a cache directory.
fn artifact_kinds(m: &Manifest, out: &mut Vec<Invalid>) {
    let own = m.id.to_string();
    // Folded name → the spelling first seen.
    let mut folded: BTreeMap<String, &str> = BTreeMap::new();
    for (i, a) in m.contributes.analyzers.iter().enumerate() {
        let base = format!("/contributes/analyzers/{i}");
        let mut at = vec![(format!("{base}/artifact"), &a.artifact, "makes")];
        if let AnalyzerInputs::Artifacts { kinds } = &a.inputs {
            at.extend(
                kinds
                    .iter()
                    .enumerate()
                    .map(|(j, k)| (format!("{base}/inputs/kinds/{j}"), k, "reads")),
            );
        }
        for (path, kind, verb) in at {
            let Some((plugin, name)) = kind.pack() else {
                continue;
            };
            let problem = if plugin != own {
                Some((
                    "artifactKindForeign",
                    format!(
                        "analyzer {}: {verb} {kind}, a kind of another plugin ({plugin})",
                        a.id
                    ),
                ))
            } else if is_device_name(name) {
                Some((
                    "artifactKindReserved",
                    format!(
                        "analyzer {}: {kind}: {name:?} is a Windows device name",
                        a.id
                    ),
                ))
            } else {
                match folded.get(&name.to_ascii_lowercase()) {
                    Some(first) if *first != name => Some((
                        "artifactKindCase",
                        format!(
                            "analyzer {}: {kind} differs from the manifest's {plugin}:{first} only in case",
                            a.id
                        ),
                    )),
                    Some(_) => None,
                    None => {
                        folded.insert(name.to_ascii_lowercase(), name);
                        None
                    }
                }
            };
            if let Some((reason, why)) = problem {
                out.push(Invalid::manifest(&path, reason, why).with("kind", kind.to_string()));
            }
        }
    }
}

/// Each analyzer's `artifactSchema` (#451): a pack kind's format is declared on the analyzer
/// making it (`artifactSchemaMissing` without one), a built-in's is fin-core's
/// (`artifactSchemaBuiltin`), it is inside 8B's subset and its compile budget (`artifactSchema`,
/// with the subset's `at` and `problem`), and the manifest's analyzers making one kind declare
/// the same `kv` and an equal schema (`artifactSchemaMismatch`, on the later one).
fn artifact_schemas(m: &Manifest, out: &mut Vec<Invalid>) {
    // Kind → the first analyzer's (kv, schema).
    let mut first: BTreeMap<&ArtifactKind, (u32, &SchemaSubset)> = BTreeMap::new();
    for (i, a) in m.contributes.analyzers.iter().enumerate() {
        let at = format!("/contributes/analyzers/{i}/artifactSchema");
        let kind = a.artifact.to_string();
        let schema = match (&a.artifact_schema, a.artifact.pack().is_some()) {
            (None, false) => continue,
            (None, true) => {
                out.push(
                    Invalid::manifest(
                        &at,
                        "artifactSchemaMissing",
                        format!(
                            "analyzer {}: {kind} is a pack's kind: declare its artifactSchema",
                            a.id
                        ),
                    )
                    .with("kind", kind),
                );
                continue;
            }
            (Some(_), false) => {
                out.push(
                    Invalid::manifest(
                        &at,
                        "artifactSchemaBuiltin",
                        format!(
                            "analyzer {}: {kind} is built in; its format is the host's",
                            a.id
                        ),
                    )
                    .with("kind", kind),
                );
                continue;
            }
            (Some(s), true) => s,
        };
        if let Err(e) = schema.check() {
            out.push(
                Invalid::manifest(
                    &at,
                    "artifactSchema",
                    format!(
                        "analyzer {}: artifact schema at {:?}: {}",
                        a.id, e.at, e.message
                    ),
                )
                .with("at", e.at)
                .with("problem", e.problem),
            );
            continue;
        }
        match first.get(&a.artifact) {
            None => {
                first.insert(&a.artifact, (a.kv, schema));
            }
            Some((kv, s)) if *kv != a.kv || *s != schema => {
                let (field, what) = if *kv != a.kv {
                    (
                        "kv",
                        format!("kv {} where an earlier analyzer declares {kv}", a.kv),
                    )
                } else {
                    (
                        "artifactSchema",
                        "another schema than an earlier analyzer".to_string(),
                    )
                };
                out.push(
                    Invalid::manifest(
                        &format!("/contributes/analyzers/{i}/{field}"),
                        "artifactSchemaMismatch",
                        format!("analyzer {}: makes {kind} with {what}", a.id),
                    )
                    .with("kind", kind),
                );
            }
            Some(_) => {}
        }
    }
}

fn inputs(a: &AnalyzerContribution, push: &mut impl FnMut(&str, &str, String)) {
    let ok = match &a.inputs {
        AnalyzerInputs::Audio { rate, channels } => {
            *rate == AUDIO_RATE && *channels == AUDIO_CHANNELS
        }
        AnalyzerInputs::Artifacts { kinds } => {
            !kinds.is_empty() && kinds.iter().collect::<BTreeSet<_>>().len() == kinds.len()
        }
    };
    if !ok {
        push(
            "/inputs",
            "analyzerInputs",
            format!(
                "audio is {AUDIO_RATE} Hz with {AUDIO_CHANNELS} channel; artifacts name kinds, each once"
            ),
        );
    }
}

fn params(a: &AnalyzerContribution, push: &mut impl FnMut(&str, &str, String)) {
    if let Err(e) = a.params.check() {
        push(
            "/params",
            "analyzerParams",
            format!("params schema at {:?}: {}", e.at, e.message),
        );
        return;
    }
    let Some(defaults) = &a.defaults else {
        return;
    };
    // Defaults need not name what a request must: drop `required` at the top.
    let mut open = a.params.as_value().clone();
    if let Value::Object(o) = &mut open {
        o.remove("required");
    }
    if let Err(problems) = validate_args(&SchemaSubset::new(open), defaults) {
        let first = problems
            .first()
            .map_or_else(String::new, |p| format!("{}: {}", p.path, p.message));
        push(
            "/defaults",
            "analyzerDefaults",
            format!("the defaults are not values of params ({first})"),
        );
    }
}

fn applies_to(a: &AnalyzerContribution, push: &mut impl FnMut(&str, &str, String)) {
    let t = &a.applies_to;
    if let Some(langs) = &t.languages
        && (!langs.iter().all(|l| language_tag_ok(l))
            || langs.iter().collect::<BTreeSet<_>>().len() != langs.len())
    {
        push(
            "/appliesTo/languages",
            "analyzerLanguage",
            "languages are BCP 47 tags, each once".into(),
        );
    }
    if t.media.is_empty() || t.media.iter().collect::<BTreeSet<_>>().len() != t.media.len() {
        push(
            "/appliesTo/media",
            "analyzerMedia",
            "media names audio or video, each once".into(),
        );
    }
}

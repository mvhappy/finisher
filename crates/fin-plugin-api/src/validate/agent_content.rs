//! A pack's agent-facing content (8J Task 8; plugins-first-class §3.2): each listed role, saved
//! prompt and skill file is read, parsed with the definitions' own checks
//! ([`crate::definitions`]), and named once per kind. A bad file is
//! `PLUGIN_MANIFEST_INVALID {path, file, reason: role | prompt | skill, problems}`, `problems`
//! the definition's first [`Problem`] (the field, a stable reason and words), so an install is
//! refused for what the server would refuse. A name is `[a-z0-9][a-z0-9-]{0,63}` (the parsers admit a slug, which is within it); what
//! other definitions name (a prompt's role, a role's skills, a spawned role) is checked at use,
//! not here (fc §3.2). Only the kinds the host consumes are read: another is refused by
//! presence in [`super::content`].

use std::collections::BTreeSet;

use serde_json::json;

use super::{Invalid, PackageFiles};
use crate::content_ref::is_content_name;
use crate::contribution::ContributionKind;
use crate::definitions::{Problem, parse_role, parse_saved_prompt, parse_skill};
use crate::manifest::Manifest;

/// The largest role, saved-prompt or skill file accepted: the definitions bound their own text
/// (`AGENT_TEXT_MAX`, the skill token budget); this bounds what is read to find out.
pub const MAX_AGENT_CONTENT_BYTES: usize = 256 * 1024;

/// One kind's key, the reason of a refused file, the reason of a repeated name and the parse
/// that answers the file's name or its first problem.
struct Family {
    kind: ContributionKind,
    invalid: &'static str,
    duplicate: &'static str,
    parse: fn(&str) -> Result<String, Problem>,
}

const FAMILIES: [Family; 3] = [
    Family {
        kind: ContributionKind::Roles,
        invalid: "role",
        duplicate: "duplicateRole",
        parse: |t| parse_role(t).map(|p| p.definition.name),
    },
    Family {
        kind: ContributionKind::Prompts,
        invalid: "prompt",
        duplicate: "duplicatePrompt",
        parse: |t| parse_saved_prompt(t).map(|p| p.definition.name),
    },
    Family {
        kind: ContributionKind::Skills,
        invalid: "skill",
        duplicate: "duplicateSkill",
        parse: |t| parse_skill(t).map(|p| p.definition.slug),
    },
];

pub(super) fn check(
    m: &Manifest,
    files: &dyn PackageFiles,
    eaten: &[ContributionKind],
    out: &mut Vec<Invalid>,
) {
    let c = &m.contributes;
    for (family, list) in FAMILIES.iter().zip([&c.roles, &c.prompts, &c.skills]) {
        if eaten.contains(&family.kind) {
            kind(family, list.as_deref().unwrap_or_default(), files, out);
        }
    }
}

fn kind(f: &Family, list: &[String], files: &dyn PackageFiles, out: &mut Vec<Invalid>) {
    let key = f.kind.key();
    let mut names = BTreeSet::new();
    for (i, file) in list.iter().enumerate() {
        let path = format!("/contributes/{key}/{i}");
        // A missing or unsafe file is reported by `files`.
        let Some(bytes) = files.read(file) else {
            continue;
        };
        if bytes.len() > MAX_AGENT_CONTENT_BYTES {
            out.push(
                Invalid::manifest(
                    &path,
                    "agentContentSize",
                    format!(
                        "{file}: {} bytes; a {} file is at most {MAX_AGENT_CONTENT_BYTES}",
                        bytes.len(),
                        f.invalid
                    ),
                )
                .with("file", file.clone())
                .with("bytes", bytes.len())
                .with("max", MAX_AGENT_CONTENT_BYTES),
            );
            continue;
        }
        let parsed = std::str::from_utf8(&bytes)
            .map_err(|e| Problem {
                field: String::new(),
                reason: "notUtf8".into(),
                message: format!("not UTF-8: {e}"),
            })
            .and_then(f.parse);
        match parsed {
            Err(p) => out.push(
                Invalid::manifest(&path, f.invalid, format!("{file}: {}", words(&p)))
                    .with("file", file.clone())
                    .with("problems", json!([p])),
            ),
            Ok(name) => {
                // Each parser admits only a slug, within `[a-z0-9][a-z0-9-]{0,63}` (the manifest
                // grammar of a content name, `is_content_name`), so no further name check is
                // needed; a skill's file is also named for its slug, as `guide.ts` requires.
                debug_assert!(is_content_name(&name), "{name}");
                if f.kind == ContributionKind::Skills && base_name(file) != format!("{name}.md") {
                    out.push(
                        Invalid::manifest(
                            &path,
                            "skillFileName",
                            format!("{file}: a skill's file is named for its slug ({name}.md)"),
                        )
                        .with("file", file.clone())
                        .with("name", name.clone()),
                    );
                }
                if !names.insert(name.clone()) {
                    out.push(
                        Invalid::manifest(
                            &path,
                            f.duplicate,
                            format!("{file}: {} {name} is listed twice", f.invalid),
                        )
                        .with("file", file.clone())
                        .with("name", name),
                    );
                }
            }
        }
    }
}

/// The last component of a package path.
fn base_name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// `field: message`, or the message alone for the file as a whole.
fn words(p: &Problem) -> String {
    if p.field.is_empty() {
        p.message.clone()
    } else {
        format!("{}: {}", p.field, p.message)
    }
}

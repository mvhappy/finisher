//! `project.setContentLanguage` (schema 15; sub-project 9 O19, arch §17.1): sets the project's
//! content language, the language of its speech and captions (not of the interface), or
//! returns it to unset when `language` is absent.
//!
//! The model holds one spelling of a language, so `language` is a well-formed BCP 47 tag in
//! canonical case ([`language_tag_ok`]) of at most [`MAX_CONTENT_LANGUAGE_BYTES`] bytes; no
//! registry of languages is consulted. Anything else is `INVALID_OP {op, field: "language",
//! reason}`: `language` (not a tag), `notCanonical` (a tag in another case, with `canonical`),
//! `tooLong`, or `undetermined` for `und` in any case: unset is how a project says it has no
//! language, and the server reads `und` as "none asked". The message quotes at most the first
//! [`MAX_CONTENT_LANGUAGE_BYTES`] bytes of what was sent.
//!
//! It writes the member `contentLanguage`, new in its step, and nothing else, so the step is
//! additive. The member is an entity of its own, of kind `project` and named by its key: the
//! diff records its one parameter, so another author's set or unset is a change the seen-rev
//! judgment finds and a conflict names (`rebase::seen`), as any setter's. The inverse is one
//! `project.setContentLanguage` carrying the previous value (absent included).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::analysis::{canonical_language, language_tag_ok};
use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::Project;
use crate::ops::util::{OpDiff, wrong_op};
use crate::ops::{Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::{Diff, EntityKind};

/// The member the op sets, as a footprint parameter of the project.
const MEMBER: &str = "contentLanguage";

/// The longest content language tag the model holds, in bytes (structural); the op's JSON
/// schema says the same (`maxLength`).
const MAX_CONTENT_LANGUAGE_BYTES: usize = 64;

/// `project.setContentLanguage`: the project's content language is `language`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSetContentLanguage {
    /// A BCP 47 tag in canonical case (`en`, `pt-BR`); absent returns the project to unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64))]
    pub language: Option<String>,
}

impl From<ProjectSetContentLanguage> for Op {
    fn from(op: ProjectSetContentLanguage) -> Op {
        Op::ProjectSetContentLanguage(op)
    }
}

/// BCP 47's "undetermined": no language, which the model says by leaving the member unset.
const UNDETERMINED: &str = "und";

/// `tag` quoted for a message: whole, or its first [`MAX_CONTENT_LANGUAGE_BYTES`] bytes.
fn quoted(tag: &str) -> String {
    if tag.len() <= MAX_CONTENT_LANGUAGE_BYTES {
        return format!("{tag:?}");
    }
    let end = (0..=MAX_CONTENT_LANGUAGE_BYTES)
        .rev()
        .find(|i| tag.is_char_boundary(*i))
        .unwrap_or(0);
    format!("{:?}… ({} bytes)", &tag[..end], tag.len())
}

fn invalid(tag: &str, reason: &str, canonical: Option<&str>) -> CoreError {
    let mut details = json!({ "op": NAME, "field": "language", "reason": reason });
    let tag = quoted(tag);
    let (message, fix) = match canonical {
        Some(c) => {
            details["canonical"] = json!(c);
            (
                format!("{tag} is not in canonical case"),
                format!("send `{c}`"),
            )
        }
        None if reason == "undetermined" => (
            format!("{tag} names no language: an unset content language says that"),
            "leave `language` out to unset it".to_string(),
        ),
        None => (
            format!("{tag} is not a content language this model holds"),
            format!(
                "name a language as BCP 47 in at most {MAX_CONTENT_LANGUAGE_BYTES} bytes, e.g. \
                 en, de or pt-BR; leave `language` out to unset it"
            ),
        ),
    };
    CoreError::new("INVALID_OP", message)
        .with_details(details)
        .with_fix(fix)
}

/// `tag` as the model holds it, or why it does not (module docs).
fn check(tag: &str) -> Result<(), CoreError> {
    if tag.len() > MAX_CONTENT_LANGUAGE_BYTES {
        return Err(invalid(tag, "tooLong", None));
    }
    // In any case: `notCanonical` would say to send the `und` this refuses.
    if tag.eq_ignore_ascii_case(UNDETERMINED) {
        return Err(invalid(tag, "undetermined", None));
    }
    if language_tag_ok(tag) {
        return Ok(());
    }
    // Only a difference of case earns the `notCanonical` answer: `canonical_language` trims,
    // and surrounding white space is not a tag.
    match canonical_language(tag) {
        Ok(c) if c.eq_ignore_ascii_case(tag) => Err(invalid(tag, "notCanonical", Some(&c))),
        _ => Err(invalid(tag, "language", None)),
    }
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    _bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let Op::ProjectSetContentLanguage(p) = op else {
        return Err(wrong_op(op));
    };
    if let Some(tag) = &p.language {
        check(tag)?;
    }
    let before = std::mem::replace(&mut project.content_language, p.language.clone());
    diff.record_path_of(EntityKind::Project, MEMBER, None, MEMBER);
    Ok(vec![ProjectSetContentLanguage { language: before }.into()])
}

/// Sets the project's `contentLanguage`.
pub(crate) fn footprint(_op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    f.touches.push((MEMBER.into(), Touch::Param(MEMBER.into())));
    f
}

/// No timeline positions.
pub(crate) fn positions_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// The inverse is one `project.setContentLanguage`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "project.setContentLanguage";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// No id references.
pub(crate) fn refs_mut(_op: &mut Op) -> Vec<&mut String> {
    Vec::new()
}

/// No ids.
pub(crate) fn ids(_op: &Op) -> Vec<&str> {
    Vec::new()
}

/// Allocates nothing.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}

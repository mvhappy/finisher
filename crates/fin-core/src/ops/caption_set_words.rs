//! `caption.setWords`: a caption's words and transcript source, exactly. It is the inverse of
//! `caption.setText`, `caption.split` and `caption.merge`, and since plan 8C (Decision 22,
//! owner question 10 (a)) also a client op: `fin caption resync` writes the words a transcript
//! gives a caption, and the block's `source` moves to that artifact and word range in the same
//! op.
//!
//! - Structural (every mode, replay included): at least one word, no control character, ordered
//!   and not overlapping ([`check_caption_words`]).
//! - A client's (policy, [`check_client`]): the track is not locked (`TRACK_LOCKED`); at most
//!   [`crate::captions::MAX_CAPTION_WORDS`] words (`CAPTION_TOO_LONG`); each word's text is
//!   not blank, at most [`MAX_WORD_BYTES`] bytes and holds no control or bidi character (the
//!   transcript's rule) ([`crate::analysis::forbidden_char`]; `INVALID_OP {word, max,
//!   actual}` for the bytes); every time lies inside the block's shown range `[0, duration]`
//!   (`INVALID_RANGE`); a `source` names a transcript artifact ref (`ar:transcript:<hex16>`)
//!   and a non-empty word range (`INVALID_OP`, `reason: kind` for a ref of another kind).
//!   Whether the project can reach that artifact is the server's to judge (#728): fin-core
//!   holds no artifact index.
//! - Inverses and other internal applies keep times outside the item (an undo restores what a
//!   start trim moved out, Decision 13) and are not re-judged: they only restore words a
//!   caption held. A re-run of a stored client record (a copy of unknown origin,
//!   `history::rerun`) judges this op alone the same way; its other ops keep the client's
//!   checks (#728 O2).
//!
//! The word times are item-relative, so a rebase maps them through the content offsets of the
//! steps between (Decision 16); a stale client op whose mapped times leave the shown range is
//! refused at the head, as a stale `keyframe.set` is. The diff records the item's
//! `caption.words`; the inverse sets the old words and source.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::analysis::{
    ArtifactKind, ArtifactRef, BuiltinArtifactKind, MAX_WORD_BYTES, forbidden_char,
};
use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{CaptionSource, Project, Word};
use crate::ops::caption_set_text::WORDS;
use crate::ops::util::{
    OpDiff, block_mut, caption_at, check_caption_words, check_unlocked, check_word_count, wrong_op,
};
use crate::ops::{Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// `caption.setWords`: `item`'s words become `words`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionSetWords {
    pub item: String,
    pub words: Vec<Word>,
    /// The caption's source (none: no source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CaptionSource")]
    pub source: Option<CaptionSource>,
}

impl From<CaptionSetWords> for Op {
    fn from(op: CaptionSetWords) -> Op {
        Op::CaptionSetWords(op)
    }
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let Op::CaptionSetWords(s) = op else {
        return Err(wrong_op(op));
    };
    let id = bindings.resolve(&s.item)?;
    let (ti, i) = caption_at(project, &id)?;
    if !bindings.words_as_inverse() {
        check_unlocked(ti.get(project), Some(&id), bindings)?;
    }
    check_word_count(&id, s.words.len(), bindings)?;
    check_caption_words(&s.words, None)?;
    if !bindings.words_as_inverse() {
        check_client(s, ti.get(project).items[i].duration)?;
    }
    let track = ti.get(project).id.clone();
    let block = block_mut(project, ti, i)?;
    let old = std::mem::replace(&mut block.words, s.words.clone());
    let source = std::mem::replace(&mut block.source, s.source.clone());
    diff.record_path(&track, &id, WORDS);
    Ok(vec![
        CaptionSetWords {
            item: id,
            words: old,
            source,
        }
        .into(),
    ])
}

/// The only kind a caption's source names.
const TRANSCRIPT: ArtifactKind = ArtifactKind::Builtin(BuiltinArtifactKind::Transcript);

/// A client's checks beyond the structural ones (module docs): word texts, times inside the
/// shown range `[0, duration]`, and the source's shape.
fn check_client(s: &CaptionSetWords, duration: Rational) -> Result<(), CoreError> {
    for (k, w) in s.words.iter().enumerate() {
        // The transcript's rule (`Transcript::validate`): some text, no control or bidi
        // character; a transcript word may hold a space ("New York", "10 000").
        let bad = w.text.chars().find(|&c| forbidden_char(c));
        if w.text.trim().is_empty() || bad.is_some() {
            let cp = bad.map(|c| format!("U+{:04X}", u32::from(c)));
            return Err(CoreError::new(
                "INVALID_OP",
                format!(
                    "word {k} ({:?}) is blank or holds a control or bidi character",
                    w.text
                ),
            )
            .with_details(json!({ "item": s.item, "path": "words", "word": k, "codePoint": cp }))
            .with_fix("give each word some text, without control or bidi characters"));
        }
        if w.text.len() > MAX_WORD_BYTES {
            return Err(CoreError::new(
                "INVALID_OP",
                format!("word {k} is {} bytes, over {MAX_WORD_BYTES}", w.text.len()),
            )
            .with_details(json!({ "item": s.item, "path": "words", "word": k,
                                  "max": MAX_WORD_BYTES, "actual": w.text.len() }))
            .with_fix(format!("keep each word to {MAX_WORD_BYTES} bytes of UTF-8")));
        }
    }
    check_caption_words(&s.words, Some(duration))?;
    if let Some(src) = &s.source {
        let [first, end] = src.word_range;
        let kind = ArtifactRef::parse(&src.artifact).map(|a| a.kind);
        if kind.as_ref().is_ok_and(|k| *k != TRANSCRIPT) {
            return Err(CoreError::new(
                "INVALID_OP",
                format!("source {:?} is not a transcript", src.artifact),
            )
            .with_details(
                json!({ "item": s.item, "path": "source", "artifact": src.artifact,
                                  "reason": "kind" }),
            )
            .with_fix("name a transcript artifact as ar:transcript:<hex16>"));
        }
        if kind.is_err() || first >= end {
            return Err(CoreError::new(
                "INVALID_OP",
                format!(
                    "source {:?} words [{first}, {end}) is not an artifact ref and a word range",
                    src.artifact
                ),
            )
            .with_details(
                json!({ "item": s.item, "path": "source", "artifact": src.artifact,
                                  "wordRange": src.word_range }),
            )
            .with_fix(
                "name an artifact as ar:<kind>:<hex16> and words [first, end) with first < end",
            ));
        }
    }
    Ok(())
}

/// Sets the item's `caption.words`.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::CaptionSetWords(s) = op {
        f.touches.push((s.item.clone(), Touch::Param(WORDS.into())));
    }
    f
}

/// No timeline positions.
pub(crate) fn positions_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// Every word's start and end, relative to the item (Decision 16).
pub(crate) fn offsets_mut(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::CaptionSetWords(s) => {
            let item = s.item.clone();
            s.words
                .iter_mut()
                .flat_map(|w| [&mut w.start, &mut w.end])
                .map(|t| (item.clone(), t))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The inverse is one `caption.setWords`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "caption.setWords";
/// Whether the op is produced only as an inverse and never accepted from clients: a client op
/// since plan 8C (Decision 22).
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::CaptionSetWords(s) => vec![&mut s.item],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::CaptionSetWords(s) => vec![&s.item],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}

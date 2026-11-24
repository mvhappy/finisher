//! `compose::caption_import`: `fin caption import` (spec §5.5). An op allocates at most one id
//! (plan 4C Decision 17), so the import expands here into one `item.insert` per block, after
//! the copy of a preset it names (arch D48, #316).

use serde_json::json;

use crate::captions::{blocks, find_style, presets};
use crate::compose::Composed;
use crate::compose::style_apply::apply_preset;
use crate::error::CoreError;
use crate::model::{CaptionBlock, CaptionStyle, ItemBody, Project, Word};
use crate::ops::util::{not_found, track_index};
use crate::ops::{InsertMode, ItemInsert, Op};
use crate::time::Rational;

/// The placeholder a preset's copy is bound to.
const STYLE: &str = "$style";

/// Ops for importing `words` (times from the transcript's start) as captions of `style` (a
/// preset or a project style) on `track`, the transcript's time 0 at `at`. A preset is copied
/// into the project first ([`apply_preset`]: a `style.add` bound to `$style`, or the project
/// style an earlier import made of it), and the captions name the copy. The words split into
/// blocks by that style's rule ([`blocks`]), each an `item.insert` in `overwrite` mode named
/// `$cap<n>` (n from 1, in time order) with its words relative to its start. `echo` is
/// `{ mode: "overwrite", style, blocks }`, `style` the style the captions name. No words: no
/// ops (no copy either). `NOT_FOUND` for an unknown track or style, `TIME_OVERFLOW` when a
/// block's times overflow (the whole import fails); every other check is the inserts' own (a
/// caption track, a block at least one frame long).
pub fn caption_import(
    project: &Project,
    track: &str,
    at: Rational,
    words: &[Word],
    style: &str,
) -> Result<Composed, CoreError> {
    // A literal naming nothing gets `didYouMean` (spec 4 §4.9.1).
    let run = || -> Result<Composed, CoreError> {
        track_index(project, track)?;
        let drafts = blocks(words, splitting_rule(project, style)?)?;
        if drafts.is_empty() {
            return Ok(Composed {
                ops: Vec::new(),
                echo: json!({ "mode": "overwrite", "style": style, "blocks": 0 }),
            });
        }
        let named = apply_preset(project, style, STYLE)?;
        let mut ops: Vec<Op> = Vec::with_capacity(drafts.len() + 1);
        let copies = named.op.is_some();
        ops.extend(named.op);
        for (n, b) in drafts.into_iter().enumerate() {
            ops.push(
                ItemInsert {
                    id: format!("$cap{}", n + 1),
                    track: track.to_string(),
                    at: at.checked_add(b.start)?,
                    duration: b.end.checked_sub(b.start)?,
                    mode: InsertMode::Overwrite,
                    body: ItemBody::Caption {
                        block: CaptionBlock {
                            words: b.words,
                            style: named.style.clone(),
                            overrides: Default::default(),
                            source: None,
                        },
                    },
                }
                .into(),
            );
        }
        let blocks = ops.len() - usize::from(copies);
        let echo = json!({ "mode": "overwrite", "style": named.style, "blocks": blocks });
        Ok(Composed { ops, echo })
    };
    run().map_err(|e| crate::apply::hint_not_found(e, project))
}

/// The style whose `maxChars`, `maxLines`, `gap` and `maxDuration` split the import: a preset
/// from the catalogue ([`presets::preset`]: the values its copy holds), a project style as
/// stored.
fn splitting_rule<'a>(project: &'a Project, style: &str) -> Result<&'a CaptionStyle, CoreError> {
    if style.starts_with(crate::captions::PRESET_PREFIX) {
        presets::preset(style).ok_or_else(|| not_found("style", style))
    } else {
        find_style(project, style)
    }
}

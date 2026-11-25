//! Multi-op builders (plan 4C Decision 17): pure functions that turn one `fin` command into the
//! primitive ops it sends, read off a project. They are never ops themselves: what they build
//! is committed, applied and undone as the ops it is.

use serde_json::Value;

use crate::ops::Op;

mod audio;
mod captions;
mod overwrite;
mod paper_cut;
mod paper_edit;
mod resync_line;
mod split;
mod style_apply;
mod transcript_captions;
mod transition;

pub use audio::clip_with_audio;
pub use captions::caption_import;
pub use overwrite::overwrite;
pub use paper_edit::{PaperMode, paper_edit};
pub use split::split_linked;
pub use style_apply::{PresetStyle, StyleCopy, apply_preset, apply_zone, copy_of, copy_of_style};
pub use transcript_captions::{caption_resync, captions_from_transcript};
pub use transition::transition_with_links;

/// What a builder sends: the ops, in order, and echo data saying what it decided (for `fin`'s
/// output).
#[derive(Debug, Clone, PartialEq)]
pub struct Composed {
    pub ops: Vec<Op>,
    pub echo: Value,
}

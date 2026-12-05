//! Which parsed commands are writes ([`Write::from_cmd`]).

use super::{Edit, Write, asset, bin, clip, effect, fonts, mask, project, style, track};

impl Write {
    /// The write a parsed command holds, the same for a shell call and a `batch` or `apply`
    /// line (plan 7G Decision 3); `Err` hands back a command no `Write` holds (a read, or one
    /// that makes its own history). The registry's `composable` rows are exactly the `Ok`s.
    pub(crate) fn from_cmd(cmd: crate::Cmd) -> Result<Write, Box<crate::Cmd>> {
        use crate::Cmd as C;
        use asset::{AssetCmd, AssetEdit};
        use fonts::{FontEdit, FontsCmd};
        Ok(match cmd {
            C::Asset(AssetCmd::Add(a)) => Write::AssetAdd(a),
            C::Asset(AssetCmd::Update(a)) => Write::AssetUpdate(a),
            C::Clip(clip::ClipCmd::Insert(a)) => Write::ClipInsert(a),
            C::Clip(clip::ClipCmd::Trim(a)) => Write::ClipTrim(a),
            C::Clip(clip::ClipCmd::Delete(a)) => Write::ClipDelete(a),
            C::Asset(AssetCmd::Move(a)) => Write::Edit(Edit::Asset(AssetEdit::Move(a))),
            C::Asset(AssetCmd::Remove(a)) => Write::Edit(Edit::Asset(AssetEdit::Remove(a))),
            C::Image(c) => Write::Edit(Edit::Image(c)),
            C::Graphic(c) => Write::Edit(Edit::Graphic(c)),
            C::Item(c) => Write::Edit(Edit::Item(c)),
            C::Transition(c) => Write::Edit(Edit::Transition(c)),
            C::Track(c) if !matches!(c, track::TrackCmd::Ls(_)) => Write::Edit(Edit::Track(c)),
            C::Timeline(c) => Write::Edit(Edit::Timeline(c)),
            C::Project(project::ProjectCmd::Set(a)) => Write::Edit(Edit::Project(a)),
            C::Marker(c) => Write::Edit(Edit::Marker(c)),
            C::Bin(c) if !matches!(c, bin::BinCmd::Ls(_)) => Write::Edit(Edit::Bin(c)),
            C::Param(c) => Write::Edit(Edit::Param(c)),
            C::Keyframe(c) => Write::Edit(Edit::Keyframe(c)),
            C::Effect(c) if !matches!(c, effect::EffectCmd::Ls(_)) => Write::Edit(Edit::Effect(c)),
            C::Mask(c) if !matches!(c, mask::MaskCmd::Ls(_)) => Write::Edit(Edit::Mask(c)),
            C::Caption(c) => Write::Edit(Edit::Caption(c)),
            C::Transcript(c) if c.is_edit() => Write::Edit(Edit::Transcript(c)),
            C::Style(c) if !matches!(c, style::StyleCmd::Ls) => Write::Edit(Edit::Style(c)),
            C::Fonts(FontsCmd::Pin(a)) => Write::Edit(Edit::Font(FontEdit::Pin(a))),
            C::Fonts(FontsCmd::Repin(a)) => Write::Edit(Edit::Font(FontEdit::Repin(a))),
            C::Fonts(FontsCmd::Unpin(a)) => Write::Edit(Edit::Font(FontEdit::Unpin(a))),
            other => return Err(Box::new(other)),
        })
    }
}

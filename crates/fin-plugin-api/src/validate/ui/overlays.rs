//! Overlay mappings (first-class spec §5.3, §5.13; plan 8K Task 3), checked wherever listed.
//! Besides [`super::bindings`]' space and slot reasons, all `PLUGIN_MANIFEST_INVALID` at the
//! offending pointer:
//! - `overlaySource`: not exactly one of `artifact` (with `marks`) and `slot` (whose pointer
//!   selects the marks, so no `marks`);
//! - `artifactUnknown` (not a built-in or `@<publisher>/<name>:<kind>` artifact kind),
//!   `reserved {name}` (a built-in kind not produced yet, 8D–8F, or a mark set name 8D
//!   reserves), `marksUnknown` (no `marks`, or not one of the artifact's mark sets: a
//!   transcript's are `fin_core::analysis::MarkSet`'s; a pack kind's a name until its artifacts
//!   declare theirs);
//! - `shapeTarget` (a mark shape not drawn where the overlay is), `overlayTarget` (a clip
//!   overlay not for `item:<kind>` or `effect:<kind>`), and a clip overlay's space is always
//!   `itemTime` (`spaceTarget`).
//!
//! An overlay may read another plugin's slot (a read, as a `slot.` context path); the plugin's
//! own needs its `slots`.

use fin_core::analysis::{ArtifactKind, BuiltinArtifactKind, MarkSet, RESERVED_MARK_SETS};

use super::super::Invalid;
use super::bindings::{Target, on_name, slot, space, target};
use super::tree::when;
use crate::manifest::Manifest;
use crate::manifest::ui::context::segment;
use crate::manifest::ui::spaces::{On, Space};

const UI: &str = "/contributes/ui/overlays";

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let Some(o) = m.contributes.ui.as_ref().and_then(|u| u.overlays.as_ref()) else {
        return;
    };
    for (key, on, list) in [
        ("timeline", On::Timeline, &o.timeline),
        ("preview", On::Preview, &o.preview),
    ] {
        for (i, x) in list.iter().flatten().enumerate() {
            let at = format!("{UI}/{key}/{i}");
            when(x.when.as_ref(), &format!("{at}/when"), out);
            space(&x.space, on, &format!("{at}/space"), out);
            if !x.shape.drawn_on(on) {
                out.push(Invalid::manifest(
                    &format!("{at}/as"),
                    "shapeTarget",
                    format!("a {} is not drawn on the {}", x.shape.as_str(), on_name(on)),
                ));
            }
            source(
                m,
                Source::of(x.artifact.as_deref(), x.slot.as_deref(), x.marks.as_deref()),
                &at,
                out,
            );
        }
    }
    for (i, x) in o.clip.iter().flatten().enumerate() {
        let at = format!("{UI}/clip/{i}");
        when(x.when.as_ref(), &format!("{at}/when"), out);
        if space(&x.space, On::Timeline, &format!("{at}/space"), out)
            .is_some_and(|s| s != Space::ItemTime)
        {
            out.push(Invalid::manifest(
                &format!("{at}/space"),
                "spaceTarget",
                "a clip overlay is drawn in itemTime",
            ));
        }
        if !matches!(
            target(m, &x.target),
            Some(Target::Item(_) | Target::KernelEffect(_) | Target::PackEffect { .. })
        ) {
            out.push(Invalid::manifest(
                &format!("{at}/for"),
                "overlayTarget",
                format!(
                    "{:?} is not a clip overlay target (item:<kind> or effect:<kind>)",
                    x.target
                ),
            ));
        }
        source(
            m,
            Source::of(x.artifact.as_deref(), x.slot.as_deref(), x.marks.as_deref()),
            &at,
            out,
        );
    }
}

/// Where an overlay's marks come from.
struct Source<'a> {
    artifact: Option<&'a str>,
    slot: Option<&'a str>,
    marks: Option<&'a str>,
}

impl<'a> Source<'a> {
    fn of(artifact: Option<&'a str>, slot: Option<&'a str>, marks: Option<&'a str>) -> Self {
        Source {
            artifact,
            slot,
            marks,
        }
    }
}

fn source(m: &Manifest, s: Source, at: &str, out: &mut Vec<Invalid>) {
    match (s.artifact, s.slot, s.marks) {
        (Some(a), None, marks) => artifact(a, marks, at, out),
        (None, Some(sl), None) => {
            slot(m, sl, true, &format!("{at}/slot"), out);
        }
        _ => out.push(Invalid::manifest(
            at,
            "overlaySource",
            "an overlay reads an artifact's marks or a slot, exactly one (a slot's pointer \
             selects its marks)",
        )),
    }
}

fn artifact(a: &str, marks: Option<&str>, at: &str, out: &mut Vec<Invalid>) {
    let a_at = format!("{at}/artifact");
    let kind = match ArtifactKind::parse(a) {
        Err(why) => return out.push(Invalid::manifest(&a_at, "artifactUnknown", why)),
        Ok(k) => k,
    };
    // A built-in artifact kind named but not produced yet (8D–8F), not a publisher scope.
    if kind.builtin().is_some_and(BuiltinArtifactKind::is_reserved) {
        return out.push(
            Invalid::manifest(
                &a_at,
                "reserved",
                format!("{a} is reserved: no analyzer produces it yet"),
            )
            .with("name", a),
        );
    }
    let Some(ms) = marks else {
        return out.push(Invalid::manifest(
            at,
            "marksUnknown",
            format!("an overlay of {a} names its mark set (marks)"),
        ));
    };
    let m_at = format!("{at}/marks");
    let unknown = |why: String| Invalid::manifest(&m_at, "marksUnknown", why);
    match kind.builtin() {
        Some(BuiltinArtifactKind::Transcript) if MarkSet::parse(ms).is_ok() => {}
        Some(_) if RESERVED_MARK_SETS.contains(&ms) => out.push(
            Invalid::manifest(
                &m_at,
                "reserved",
                format!("mark set {ms:?} is reserved for a later analyzer"),
            )
            .with("name", ms),
        ),
        Some(_) => out.push(unknown(format!("{ms:?} is not a mark set of {a}"))),
        None if segment(ms) => {}
        None => out.push(unknown(format!("{ms:?} is not a mark set name"))),
    }
}

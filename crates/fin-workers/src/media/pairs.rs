//! A clip's frames as `media.look` draws them (6D Decision 26): the nearest frame, or a
//! blended clip's pair around its source time, decoded from one [`FrameReader`] (the original's
//! or its proxy's, [`super::sources`]).

use std::fs::File;
use std::time::Instant;

use fin_codecs::{DecodedFrame, FrameReader};
use fin_core::eval::SourceRef;
use fin_media::{SampleTable, frame_at, frame_pair_at};

use super::sources::micros_since;

/// The frames a layer draws: `a` and `b` (the same index unless blended) and `b`'s weight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pick {
    pub a: usize,
    pub b: usize,
    pub w: f32,
}

impl Pick {
    /// The nearest frame at `s.time` on `table`, or (`blend`) the pair around it, kept inside
    /// the clip's source range (`s.in`…`s.out`) while `s.time` is in it.
    pub(super) fn at(table: &SampleTable, s: &SourceRef, blend: bool) -> Pick {
        if blend {
            let p = frame_pair_at(table, s.time, s.range());
            Pick {
                a: p.a,
                b: p.b,
                w: p.weight(),
            }
        } else {
            let a = frame_at(table, s.time).index;
            Pick { a, b: a, w: 0.0 }
        }
    }
}

/// Decodes `pick`'s frames from `reader` (`a` first, so a run decodes forward) and the pick
/// drawn: with two frames `a` is copied into `held`, the previous copy dropped first (one copy
/// alive at a time; none once a frame's layers draw single frames). If `b` alone fails to
/// decode, or the two frames differ in size (a stream that changes resolution), one frame is
/// drawn alone with `w = 0`: `a`, or the nearer of the two (`b` when `w > 1/2`, the
/// compositor's rule). The decode time is added to `micros`.
pub(super) fn decode<'r>(
    reader: &'r mut FrameReader<File>,
    held: &'r mut Option<DecodedFrame>,
    pick: Pick,
    micros: &mut u64,
) -> Result<(&'r DecodedFrame, &'r DecodedFrame, Pick), fin_core::CoreError> {
    *held = None;
    let started = Instant::now();
    let single = |i: usize| Pick { a: i, b: i, w: 0.0 };
    if pick.a == pick.b {
        let f = reader.frame(pick.a);
        *micros += micros_since(started);
        let f = f?;
        return Ok((f, f, pick));
    }
    let a = reader.frame(pick.a).cloned();
    let a: &'r DecodedFrame = match a {
        Ok(a) => held.insert(a),
        Err(e) => {
            *micros += micros_since(started);
            return Err(e);
        }
    };
    let b = reader.frame(pick.b);
    *micros += micros_since(started);
    match b {
        Ok(b) if b.size == a.size => Ok((a, b, pick)),
        Ok(b) if pick.w > 0.5 => Ok((b, b, single(pick.b))),
        _ => Ok((a, a, single(pick.a))),
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // tests write a fixture clip and open it by path
mod tests {
    use super::*;
    use fin_codecs::DecodeThreads;
    use fin_codecs::fixture::{ClipSpec, pattern_clip};
    use fin_container::Limits;
    use fin_media::Size;

    /// A 32-frame 160 × 90 pattern clip whose frame `broken`'s sample is overwritten, opened
    /// one frame at a time (so the earlier frame comes out before the broken one is sent).
    fn reader(broken: Option<usize>) -> (tempfile::TempDir, FrameReader<File>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        let spec = ClipSpec {
            frames: 32,
            size: Size::new(160, 90),
            keyint: 8,
            ..ClipSpec::default()
        };
        let mut bytes = pattern_clip(&spec).unwrap();
        let open = |p: &std::path::Path| {
            FrameReader::open_with(
                File::open(p).unwrap(),
                &Limits::default(),
                &fin_codecs::ProbeResult::software_only(),
                DecodeThreads::SINGLE,
            )
            .unwrap()
        };
        std::fs::write(&path, &bytes).unwrap();
        if let Some(k) = broken {
            let f = open(&path).table().frames()[k];
            bytes[f.offset as usize..][..f.size as usize].fill(0xff);
            std::fs::write(&path, &bytes).unwrap();
        }
        let r = open(&path);
        (dir, r)
    }

    /// Two frames: both decoded, `a` copied into `held`; one frame: no copy kept.
    #[test]
    fn a_pair_decodes_both_and_holds_one_copy() {
        let (_dir, mut r) = reader(None);
        let mut held = None;
        let mut micros = 0;
        let pick = Pick {
            a: 3,
            b: 4,
            w: 0.25,
        };
        let (a, b, drawn) = decode(&mut r, &mut held, pick, &mut micros).unwrap();
        assert_eq!(drawn, pick);
        assert_ne!(a.planes[0].data, b.planes[0].data, "two frames");
        assert!(held.is_some());
        let one = Pick { a: 5, b: 5, w: 0.0 };
        let (a, b, drawn) = decode(&mut r, &mut held, one, &mut micros).unwrap();
        assert_eq!((drawn, a.planes[0].data == b.planes[0].data), (one, true));
        assert!(held.is_none(), "no copy kept for a single frame");
    }

    /// A later frame that does not decode leaves the earlier one drawn alone (`w = 0`), not the
    /// layer lost.
    #[test]
    fn a_later_frame_that_does_not_decode_draws_the_earlier_alone() {
        let (_dir, mut r) = reader(Some(9));
        let mut held = None;
        let mut micros = 0;
        let pick = Pick {
            a: 8,
            b: 9,
            w: 0.75,
        };
        let (a, b, drawn) = decode(&mut r, &mut held, pick, &mut micros).unwrap();
        assert_eq!(drawn, Pick { a: 8, b: 8, w: 0.0 });
        assert_eq!(a.planes[0].data, b.planes[0].data);
    }
}

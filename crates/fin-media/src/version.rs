/// The render version (spec §2.5): part of every cache key and golden. Bump it with any change
/// that alters the CPU reference's T0 hashes or the T1 references on purpose; the T0 golden
/// test fails when hashes move without a bump.
///
/// 3: sub-project 6D (layers): premultiplied RGBA pictures and accumulation, effects, masks,
/// nested groups, images, SVG, Lottie and captions render (6A's opaque-frame renders keep their
/// bytes).
///
/// 4: the `dissolve` mixes premultiplied linear light, each side weighed by its alpha
/// (RENDER-5): mixes of sides with different alpha move; opaque and equal-alpha mixes keep
/// their bytes.
///
/// 5: captions and text slots paint `COLR` colour glyphs (version 1 paint graphs and version 0
/// layers, #203) instead of their outlines: a raster drawn with a `COLR` font moves; every
/// other T0 hash keeps its bytes.
pub const RENDER_VERSION: u32 = 5;

/// The audio version (6C plan Global Constraints): to audio what [`RENDER_VERSION`] is to
/// frames, a copy of `fin_audio::AUDIO_VERSION` (which the A0 golden test guards; `fin-audio`
/// fails to build while the two differ), kept here so the hosts, which never link `fin-audio`,
/// put it into audio cache keys (Decision 7).
///
/// 3: effect states flush to zero below 1e-30 (readiness audit RENDER-7), which moved A0 hashes;
/// it also retires `pcm48`, `pcm16m` and `wave` entries decoded before MP4 audio edit lists were
/// read run by run (MEDIAIO-1).
///
/// 4: a range that clips an item's start mixes it as the full mix does (readiness audit
/// RENDER-3, D6): the source anchor and the grids from the item's origin, a ~500 ms pre-roll
/// for its effects and stretch. Full mixes keep their bytes; the A0 range plan `01-eq` moved.
///
/// 5: Apple AAC files are trimmed by their `iTunSMPB` (stereo `.m4a` files from afconvert and
/// Music lose their 2,112 priming and padding samples), and AAC in CAF decodes through the OS
/// codec trimmed by its `pakt`: their `pcm48`, `pcm16m` and `wave` entries moved. No A0 hash
/// moved.
///
/// 6: a range that cuts an item's fade, crossfade side or keyframed gain or pan mixes it as the
/// full mix does (readiness audit RENDER-9): the plan keeps the whole evaluation's pieces, so
/// each is measured from its uncut samples. Full mixes keep their bytes; the A0 range plan
/// `09-ntsc` (from 1001/30000 s, inside a fade-in) moved.
pub const AUDIO_VERSION: u32 = 6;

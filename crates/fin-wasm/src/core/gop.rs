//! The GOP planner (Decision 9): the proxy's video samples as GOP byte spans, and the fetches
//! of whole GOPs ahead of the playhead, consecutive GOPs coalesced up to [`COALESCE_MAX`]. Pure:
//! what is already held is the caller's filter (`SparseFile::covers`).

use fin_media::jobs::ProxyTier;

use super::demux::ProxyIndex;

/// Consecutive GOPs join one fetch while it stays within 4 MiB (across the audio chunks the
/// muxer interleaves between them); a GOP larger than that is fetched whole on its own.
pub const COALESCE_MAX: u64 = 4 << 20;

/// A byte range `[from, to)` holding video samples `first_sample..=last_sample` (decode
/// order), whole GOPs. It may hold audio interleaved between them too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub from: u64,
    pub to: u64,
    pub first_sample: u64,
    pub last_sample: u64,
}

/// How far ahead of the playhead to fetch: the GOP holding the playhead, then whole GOPs until
/// `Gops(n)` more are planned or the planned samples reach `Micros(d)` past the playhead's
/// time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ahead {
    Gops(u32),
    Micros(u64),
}

impl Ahead {
    /// Decision 9: 2 GOPs on `540` (a scrub proxy's GOPs are a quarter second or one frame),
    /// 1 s on `1080`.
    pub fn for_tier(tier: ProxyTier) -> Ahead {
        match tier {
            ProxyTier::Scrub => Ahead::Gops(2),
            ProxyTier::Preview => Ahead::Micros(1_000_000),
        }
    }
}

/// Every GOP of the video track in order: from a keyframe to the sample before the next one
/// (samples before the first keyframe, if any, join the first GOP).
pub fn gops(idx: &ProxyIndex) -> Vec<Span> {
    let s = idx.video_samples();
    let mut out: Vec<Span> = Vec::new();
    for (i, x) in s.iter().enumerate() {
        let end = x.offset + x.size as u64;
        match out.last_mut() {
            Some(g) if !x.key => {
                g.from = g.from.min(x.offset);
                g.to = g.to.max(end);
                g.last_sample = i as u64;
            }
            _ => out.push(Span {
                from: x.offset,
                to: end,
                first_sample: i as u64,
                last_sample: i as u64,
            }),
        }
    }
    out
}

/// The fetches for a playhead at video sample `from_sample`: whole GOPs from the one holding
/// it, as far as `ahead` asks (clamped at the end), each run of consecutive GOPs (in decode
/// order) coalesced, with the bytes between them, while the fetch stays within
/// [`COALESCE_MAX`]. Empty past the last sample.
pub fn plan(idx: &ProxyIndex, from_sample: u64, ahead: Ahead) -> Vec<Span> {
    let all = gops(idx);
    let Some(start) = all.iter().position(|g| g.last_sample >= from_sample) else {
        return Vec::new();
    };
    let samples = idx.video_samples();
    let ts = idx.video.timescale.max(1) as i128;
    let wanted = match ahead {
        Ahead::Gops(n) => start + 1 + n as usize,
        Ahead::Micros(d) => {
            // The playhead's time plus `d`, in ticks (rounded up): GOPs until one ends there.
            let at = samples[from_sample as usize].pts as i128;
            let until = at + (d as u128 * ts as u128).div_ceil(1_000_000) as i128;
            all[start..]
                .iter()
                .position(|g| {
                    let l = samples[g.last_sample as usize];
                    l.pts as i128 + l.duration as i128 >= until
                })
                .map_or(all.len(), |k| start + k + 1)
        }
    };
    let mut out: Vec<Span> = Vec::new();
    for g in &all[start..wanted.min(all.len())] {
        match out.last_mut() {
            Some(s)
                if g.first_sample == s.last_sample + 1
                    && s.to.max(g.to) - s.from.min(g.from) <= COALESCE_MAX =>
            {
                s.from = s.from.min(g.from);
                s.to = s.to.max(g.to);
                s.last_sample = g.last_sample;
            }
            _ => out.push(*g),
        }
    }
    out
}

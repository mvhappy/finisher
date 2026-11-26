//! A track's samples in decode order (MEDIAIO-2 part 2): a list, or, for an audio track whose
//! `stsz` gives every sample one size and that has no `ctts` and no `stss` (PCM in a MOV: one
//! sample a PCM frame), its chunk and time runs, from which a sample is computed when asked
//! for. A uniform table then costs a run per chunk that does not follow the one before it in
//! the file, and per `stts` delta change, whatever its sample count: only those runs count
//! against `max_samples`. Every check the expanded table makes is made on the runs, with its
//! code and message: the `stts` and the chunks must cover every sample, no sample may run past
//! the end of the file, and every decode end must fit `i64`. A file with several faults may be
//! refused for another one first: the chunk and `stsc` boxes are read before the `stts`
//! coverage is checked.

use mp4_atom::{Stsc, Stts};

use fin_core::CoreError;

use super::reader::BoxHeader;
use super::table::Sample;
use crate::error::{corrupt, limit};

/// Samples `first..` (to the next run's `first`) start at `offset` and follow one another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChunkRun {
    first: u64,
    offset: u64,
}

/// Samples `first..` (to the next run's `first`) start at `dts`, `delta` ticks apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TimeRun {
    first: u64,
    dts: i64,
    delta: u32,
}

/// A uniform table's runs (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Uniform {
    n: u64,
    size: u32,
    chunks: Vec<ChunkRun>,
    times: Vec<TimeRun>,
    /// The last sample's decode end.
    end: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Samples {
    List(Vec<Sample>),
    Uniform(Uniform),
}

impl Default for Samples {
    fn default() -> Self {
        Samples::List(Vec::new())
    }
}

/// The run holding sample `i` (runs start at 0 and ascend).
fn run_of<T>(runs: &[T], i: u64, first: impl Fn(&T) -> u64) -> &T {
    &runs[runs.partition_point(|r| first(r) <= i) - 1]
}

impl Samples {
    pub fn len(&self) -> usize {
        match self {
            Samples::List(l) => l.len(),
            Samples::Uniform(u) => u.n as usize,
        }
    }

    pub fn get(&self, i: usize) -> Option<Sample> {
        match self {
            Samples::List(l) => l.get(i).copied(),
            Samples::Uniform(u) if (i as u64) < u.n => {
                let i = i as u64;
                let c = run_of(&u.chunks, i, |r| r.first);
                let t = run_of(&u.times, i, |r| r.first);
                Some(Sample {
                    // Within `end` (checked when the runs were built).
                    dts: t.dts + ((i - t.first) * u64::from(t.delta)) as i64,
                    cto: 0,
                    duration: t.delta,
                    size: u.size,
                    offset: c.offset + (i - c.first) * u64::from(u.size),
                    key: true,
                })
            }
            Samples::Uniform(_) => None,
        }
    }

    /// The samples' durations summed, in media ticks.
    pub fn ticks(&self) -> u64 {
        match self {
            Samples::List(l) => l.iter().map(|s| u64::from(s.duration)).sum(),
            Samples::Uniform(u) => u.end as u64,
        }
    }

    /// The samples as a list, at most `max` of them (`MEDIA_LIMIT maxSamples` otherwise): a
    /// video track's, or a track that fragments extend.
    pub fn into_list(self, max: u64) -> Result<Vec<Sample>, CoreError> {
        match self {
            Samples::List(l) => Ok(l),
            Samples::Uniform(u) if u.n > max => Err(limit("maxSamples", u.n, max)),
            Samples::Uniform(u) => {
                crate::limits::note_samples(u.n);
                let all = Samples::Uniform(u);
                Ok((0..all.len()).filter_map(|i| all.get(i)).collect())
            }
        }
    }
}

/// What [`uniform`] reads: the table's boxes, decoded.
pub(crate) struct Tables<'a> {
    pub n: u64,
    pub size: u32,
    pub stts: (&'a Stts, &'a BoxHeader),
    pub stsc: (&'a Stsc, &'a BoxHeader),
    pub chunks: &'a [u64],
    pub stbl: &'a BoxHeader,
    pub file_len: u64,
    /// The most runs kept (`max_samples`).
    pub max: u64,
}

/// The runs of a uniform table of `t.n` samples of `t.size` bytes, refused as the expanded table
/// is ([`super::table::expand`]: the same checks, codes and messages; module docs on the order).
pub(crate) fn uniform(t: Tables<'_>) -> Result<Samples, CoreError> {
    let (n, size, max) = (t.n, u64::from(t.size), t.max);
    let mut runs = 0u64;
    let mut keep = || {
        runs += 1;
        if runs > max {
            return Err(limit("maxSamples", runs, max));
        }
        Ok(())
    };
    // Times: the `stts` runs over the first `n` samples, each decode end within `i64`.
    let (stts, stts_h) = t.stts;
    // An overflow is refused after the chunks, as the expanded table refuses it.
    let (mut times, mut covered, mut dts, mut overflow) =
        (Vec::<TimeRun>::new(), 0u64, 0i64, false);
    for e in &stts.entries {
        let take = u64::from(e.sample_count).min(n - covered);
        if take == 0 {
            continue;
        }
        if times.last().is_none_or(|r| r.delta != e.sample_delta) {
            keep()?;
            times.push(TimeRun {
                first: covered,
                dts,
                delta: e.sample_delta,
            });
        }
        match i64::try_from(take * u64::from(e.sample_delta))
            .ok()
            .and_then(|span| dts.checked_add(span))
        {
            Some(end) => dts = end,
            None => overflow = true,
        }
        covered += take;
        if covered == n {
            break;
        }
    }
    if covered < n {
        return Err(corrupt(
            format!("the {} box covers {covered} of {n} samples", stts_h.name()),
            stts_h.start,
            &stts_h.name(),
        ));
    }
    // Chunks: as `sample_offsets` walks them, a run where a chunk does not follow the last.
    let (stsc, h) = t.stsc;
    let e = &stsc.entries;
    if e.first().is_none_or(|f| f.first_chunk != 1) {
        return Err(corrupt("stsc does not start at chunk 1", h.start, "stsc"));
    }
    let (mut chunks, mut placed, mut next, mut k) = (Vec::<ChunkRun>::new(), 0u64, None, 0);
    for (c, &at) in t.chunks.iter().enumerate() {
        if placed == n {
            break;
        }
        while k + 1 < e.len() && e[k + 1].first_chunk as usize <= c + 1 {
            if e[k + 1].first_chunk <= e[k].first_chunk {
                return Err(corrupt(
                    "stsc chunk numbers do not increase",
                    h.start,
                    "stsc",
                ));
            }
            k += 1;
        }
        let count = u64::from(e[k].samples_per_chunk).min(n - placed);
        if count == 0 {
            continue;
        }
        // The samples of this chunk that end within the file; the first that does not is refused.
        let fit = if at > t.file_len {
            0
        } else {
            (t.file_len - at) / size
        };
        if fit < count {
            let bad = placed + fit;
            return Err(corrupt(
                format!(
                    "sample {bad} at {} runs past the end of the file",
                    at + fit * size
                ),
                at + fit * size,
                "co64",
            ));
        }
        if next != Some(at) {
            keep()?;
            chunks.push(ChunkRun {
                first: placed,
                offset: at,
            });
        }
        next = Some(at + count * size);
        placed += count;
    }
    if placed < n {
        return Err(corrupt(
            format!("the chunks hold {placed} of {n} samples"),
            h.start,
            "stsc",
        ));
    }
    if overflow {
        return Err(corrupt("sample times overflow", t.stbl.start, "stts"));
    }
    crate::limits::note_samples(runs);
    Ok(Samples::Uniform(Uniform {
        n,
        size: t.size,
        chunks,
        times,
        end: dts,
    }))
}

#[cfg(test)]
mod tests {
    use mp4_atom::{StscEntry, SttsEntry};

    use super::*;

    fn header(kind: &[u8; 4]) -> BoxHeader {
        BoxHeader {
            kind: *kind,
            start: 0,
            body: 8,
            end: 8,
        }
    }

    /// `n` samples of 4 bytes, 10 to a chunk at `chunks`, deltas 2 then 3 from sample 5.
    fn build(n: u64, chunks: &[u64], file_len: u64, max: u64) -> Result<Samples, CoreError> {
        let stts = Stts {
            entries: vec![
                SttsEntry {
                    sample_count: 5,
                    sample_delta: 2,
                },
                SttsEntry {
                    sample_count: 1000,
                    sample_delta: 3,
                },
            ],
        };
        let stsc = Stsc {
            entries: vec![StscEntry {
                first_chunk: 1,
                samples_per_chunk: 10,
                sample_description_index: 1,
            }],
        };
        let (h, s, b) = (header(b"stts"), header(b"stsc"), header(b"stbl"));
        uniform(Tables {
            n,
            size: 4,
            stts: (&stts, &h),
            stsc: (&stsc, &s),
            chunks,
            stbl: &b,
            file_len,
            max,
        })
    }

    #[test]
    fn samples_are_computed_from_the_runs() {
        // Chunks 2 and 3 follow 1 in the file: one run; chunk 4 does not.
        let s = build(35, &[100, 140, 180, 1000], 10_000, 100).unwrap();
        let Samples::Uniform(u) = &s else {
            panic!("kept as runs")
        };
        assert_eq!((u.chunks.len(), u.times.len()), (2, 2));
        let at = |i: usize| s.get(i).unwrap();
        assert_eq!((at(0).offset, at(0).dts, at(0).duration), (100, 0, 2));
        assert_eq!((at(4).dts, at(5).dts, at(5).duration), (8, 10, 3));
        assert_eq!(
            (at(29).offset, at(30).offset, at(34).offset),
            (216, 1000, 1016)
        );
        assert_eq!((s.len(), s.ticks(), s.get(35)), (35, 5 * 2 + 30 * 3, None));
        // As a list: the same samples, within the limit.
        let list = s.clone().into_list(35).unwrap();
        assert_eq!(list, (0..35).map(|i| s.get(i).unwrap()).collect::<Vec<_>>());
        assert_eq!(s.into_list(34).unwrap_err().code, "MEDIA_LIMIT");
    }

    #[test]
    fn refused_as_the_expanded_table_is() {
        let e = build(35, &[100, 140, 180, 1000], 1010, 100).unwrap_err();
        assert_eq!(e.message, "sample 32 at 1008 runs past the end of the file");
        let e = build(35, &[100, 140], 10_000, 100).unwrap_err();
        assert_eq!(e.message, "the chunks hold 20 of 35 samples");
        let e = build(2000, &[0; 200], 10_000, 1000).unwrap_err();
        assert_eq!(e.message, "the stts box covers 1005 of 2000 samples");
        // Only runs count against the limit: 4 chunk runs and 2 time runs here.
        let e = build(35, &[100, 1000, 2000, 3000], 10_000, 5).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["max"]),
            ("MEDIA_LIMIT", &serde_json::json!(5))
        );
        assert!(build(35, &[100, 1000, 2000, 3000], 10_000, 6).is_ok());
    }
}

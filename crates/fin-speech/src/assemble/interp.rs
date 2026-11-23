//! Every word's time and timing class (the module docs of [`super`] give the rules): the
//! aligned and recogniser times first, then each run of untimed words in its slot.

use fin_core::CoreError;
use fin_core::analysis::WordTiming;

use super::{ChunkTiming, ChunkWords, MIN_INTERP_MS, failed};

/// A word's `[start, end]` once placed.
type Placed = Option<(u64, u64)>;

/// `(start, end, timing)` per word of `chunks`, in order. The chunks are checked
/// (`check_chunks`); a timed word that starts before the previous timed word ends (Task 9
/// never gives one) is `ANALYSIS_FAILED {stage: "assemble", rule: "wordOrder", at}`, before
/// anything is placed between them.
pub(super) fn place(
    chunks: &[ChunkWords],
    duration_ms: u64,
) -> Result<Vec<(u64, u64, WordTiming)>, CoreError> {
    let mut times: Vec<Placed> = Vec::new();
    let mut timing: Vec<WordTiming> = Vec::new();
    let mut weight: Vec<u64> = Vec::new();
    let mut ranges = Vec::with_capacity(chunks.len());
    for c in chunks {
        let base = times.len();
        let (lo, hi) = (c.chunk.start_ms, c.chunk.end_ms);
        match &c.timing {
            ChunkTiming::Aligned(t) => {
                for x in t {
                    times.push(x.map(|x| {
                        let end = x.end_ms.min(duration_ms);
                        (x.start_ms.min(end), end)
                    }));
                    timing.push(if x.is_some() {
                        WordTiming::Aligned
                    } else {
                        WordTiming::Interpolated
                    });
                }
            }
            ChunkTiming::AlignerFailed => {
                let all_timed = c.words.iter().all(|w| w.time.is_some());
                let mut prev = lo;
                for w in &c.words {
                    times.push(w.time.filter(|_| all_timed).map(|t| {
                        let start = t.start_ms.clamp(prev, hi);
                        let end = t.end_ms.clamp(start, hi);
                        prev = end;
                        (start, end)
                    }));
                    timing.push(WordTiming::Asr);
                }
            }
        }
        weight.extend(c.words.iter().map(|w| w.text.chars().count().max(1) as u64));
        ranges.push((base, times.len(), lo, hi));
    }
    let mut prev_end = 0u64;
    for (i, t) in times.iter().enumerate() {
        if let Some((start, end)) = *t {
            if start < prev_end {
                return Err(failed(format!(
                    "word {i} starts at {start} ms, before the previous timed word ends \
                     ({prev_end} ms)"
                ))
                .with_detail("rule", "wordOrder")
                .with_detail("at", format!("/words/{i}")));
            }
            prev_end = end;
        }
    }
    for &(cs, ce, lo, hi) in &ranges {
        let mut i = cs;
        while i < ce {
            if times[i].is_some() {
                i += 1;
                continue;
            }
            let j = (i..ce).find(|&j| times[j].is_some()).unwrap_or(ce);
            fill_run(&mut times, &weight, (cs, ce), (i, j), (lo, hi), duration_ms);
            i = j;
        }
    }
    Ok(times
        .into_iter()
        .zip(timing)
        .map(|(t, c)| {
            let (s, e) = t.unwrap_or((0, 0));
            (s, e, c)
        })
        .collect())
}

/// What a neighbour can give a short slot: all it has beyond [`MIN_INTERP_MS`].
fn spare((s, e): (u64, u64)) -> u64 {
    e.saturating_sub(s).saturating_sub(MIN_INTERP_MS)
}

/// Places the untimed words `run` of the chunk whose words are `chunk` and whose time is
/// `edges`: the slot between its neighbours, borrowed into when short, shared by weight.
fn fill_run(
    times: &mut [Placed],
    weight: &[u64],
    chunk: (usize, usize),
    run: (usize, usize),
    edges: (u64, u64),
    duration_ms: u64,
) {
    let ((cs, ce), (i, j)) = (chunk, run);
    let prev = (i > cs).then(|| i - 1);
    let next = (j < ce).then_some(j);
    // The transcript's words around the run, wherever they are (every earlier word is placed).
    let prev_end = i.checked_sub(1).and_then(|p| times[p]).map_or(0, |t| t.1);
    let next_start = times[j..]
        .iter()
        .find_map(|t| t.map(|t| t.0))
        .unwrap_or(duration_ms)
        .max(prev_end);
    let lo0 = prev.and_then(|p| times[p]).map_or(edges.0, |t| t.1);
    let hi0 = next.and_then(|n| times[n]).map_or(edges.1, |t| t.0);
    let mut lo = lo0.clamp(prev_end, next_start);
    let mut hi = hi0.clamp(lo, next_start);
    let k = (j - i) as u64;
    let need = k * MIN_INTERP_MS;
    if hi - lo < need {
        let short = need - (hi - lo);
        let left = prev.and_then(|p| times[p]).map_or(lo - prev_end, spare);
        let right = next.and_then(|n| times[n]).map_or(next_start - hi, spare);
        let mut gl = short.div_ceil(2).min(left);
        let gr = (short - gl).min(right);
        gl = (short - gr).min(left);
        lo -= gl;
        hi += gr;
        if let Some(t) = prev.and_then(|p| times[p].as_mut()) {
            t.1 = lo;
        }
        if let Some(t) = next.and_then(|n| times[n].as_mut()) {
            t.0 = hi;
        }
    }
    let len = hi - lo;
    let base = MIN_INTERP_MS.min(len / k);
    let rest = u128::from(len - base * k);
    let total: u128 = weight[i..j].iter().map(|&w| u128::from(w)).sum();
    let mut acc = 0u128;
    let mut at = lo;
    for (m, slot) in times[i..j].iter_mut().enumerate() {
        acc += u128::from(weight[i + m]);
        let end = lo + base * (m as u64 + 1) + (rest * acc / total) as u64;
        *slot = Some((at, end));
        at = end;
    }
}

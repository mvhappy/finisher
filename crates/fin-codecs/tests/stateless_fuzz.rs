//! The stateless decoders' fuzz bodies (6B-2 Task 8; `fin_codecs::testing::fuzz`) on every test
//! run: the seeds (libvpx's vectors, Task 7's structural AV1 streams and SVT-AV1 clips), the
//! committed regression inputs (`fuzz/regressions/<target>/`) and a deterministic mutation pass.
//! `FIN_FUZZ_SECONDS=<n>` runs the mutation pass for `n` seconds per target instead of its fixed
//! count, printing the executions (the local stand-in where `cargo fuzz` is not installed).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use fin_codecs::testing::fuzz::{self, av1_seeds, join, run_av1, run_vp9, split, vp9_seeds};

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn vp9() -> Vec<(String, Vec<u8>)> {
    vp9_seeds(&manifest().join("tests/data/vp9")).unwrap()
}

/// The committed inputs a fuzz run once found, for `target`.
fn regressions(target: &str) -> Vec<(String, Vec<u8>)> {
    let dir = manifest().join("fuzz/regressions").join(target);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<_> = entries
        .map(|e| {
            let e = e.unwrap();
            let name = e.file_name().into_string().unwrap();
            (name, std::fs::read(e.path()).unwrap())
        })
        .filter(|(n, _)| !n.starts_with('.'))
        .collect();
    out.sort();
    out
}

#[test]
fn split_reads_back_join() {
    let units: Vec<Vec<u8>> = vec![vec![1, 2, 3], vec![], vec![9; 300]];
    let data = join(0x23, &units);
    let (opts, back) = split(&data);
    assert_eq!(opts, 0x23);
    assert_eq!(back, units.iter().map(Vec::as_slice).collect::<Vec<_>>());
    // A length past the end takes the rest; fewer than four bytes end the input.
    assert_eq!(split(&[0, 9, 0, 0, 0, 7, 7]).1, [&[7u8, 7][..]]);
    assert_eq!(split(&[0, 1, 2]).1, Vec::<&[u8]>::new());
    assert_eq!(split(&[]), (0, Vec::new()));
    let many = join(0, &vec![vec![0u8]; fuzz::MAX_UNITS + 5]);
    assert_eq!(split(&many).1.len(), fuzz::MAX_UNITS);
}

#[test]
fn vp9_seeds_replay_clean() {
    let seeds = vp9();
    assert!(seeds.len() >= 16, "{} seeds", seeds.len());
    for (name, data) in &seeds {
        assert!(!split(data).1.is_empty(), "{name}");
        let frames = run_vp9(data);
        // Profile 1 (4:4:4) is refused; every other vector decodes.
        assert_eq!(
            frames == 0,
            name.starts_with("vp91-"),
            "{name}: {frames} frames"
        );
    }
}

#[test]
fn av1_seeds_replay_clean() {
    let seeds = av1_seeds().unwrap();
    assert!(seeds.len() >= 11, "{} seeds", seeds.len());
    for (name, data) in &seeds {
        let frames = run_av1(data);
        // The High and Professional profiles and monochrome are refused.
        assert_eq!(
            frames == 0,
            name.contains("other_format"),
            "{name}: {frames} frames"
        );
    }
}

#[test]
fn regressions_replay_clean() {
    for (name, data) in regressions("stateless_vp9") {
        eprintln!("vp9 {name}");
        run_vp9(&data);
    }
    for (name, data) in regressions("stateless_av1") {
        eprintln!("av1 {name}");
        run_av1(&data);
    }
}

/// xorshift64*: the mutation pass is the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

/// One mutant of `seed` (with `other` for splices): byte and bit edits inside a unit, a unit
/// truncated, dropped, repeated or swapped, units spliced from another seed, new options.
fn mutate(rng: &mut Rng, seed: &[u8], other: &[u8]) -> Vec<u8> {
    let (mut opts, units) = split(seed);
    let mut units: Vec<Vec<u8>> = units.into_iter().map(<[u8]>::to_vec).collect();
    for _ in 0..1 + rng.below(4) {
        if units.is_empty() {
            units.push(vec![0; 1 + rng.below(16)]);
        }
        let u = rng.below(units.len());
        let len = units[u].len();
        match rng.below(10) {
            0..=2 if len > 0 => {
                let at = rng.below(len.min(64));
                units[u][at] ^= 1 << rng.below(8);
            }
            3 if len > 0 => {
                let at = rng.below(len);
                units[u][at] = [0, 0xff, 0x80, 0x7f, 1][rng.below(5)];
            }
            4 if len > 0 => {
                let at = rng.below(len);
                units[u][at] = rng.next() as u8;
            }
            5 => units[u].truncate(rng.below(len + 1)),
            6 if units.len() > 1 => {
                units.remove(u);
            }
            7 => {
                let copy = units[u].clone();
                units.insert(rng.below(units.len() + 1), copy);
            }
            8 => {
                let v = rng.below(units.len());
                units.swap(u, v);
            }
            _ => {
                let (_, theirs) = split(other);
                if !theirs.is_empty() {
                    let t = theirs[rng.below(theirs.len())].to_vec();
                    units.insert(rng.below(units.len() + 1), t);
                }
                opts = rng.next() as u8;
            }
        }
    }
    units.truncate(fuzz::MAX_UNITS);
    join(opts, &units)
}

/// Runs `body` over mutants of `seeds`: `count` of them, or for `FIN_FUZZ_SECONDS`.
fn mutation_pass(
    target: &str,
    seeds: &[(String, Vec<u8>)],
    count: usize,
    body: fn(&[u8]) -> usize,
) {
    let budget = std::env::var("FIN_FUZZ_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_secs);
    let mut rng = Rng(0x6b2_7a5c_8f00_d00d ^ target.len() as u64);
    let start = Instant::now();
    let (mut execs, mut decoded) = (0usize, 0usize);
    loop {
        let done = match budget {
            Some(b) => start.elapsed() >= b,
            None => execs >= count,
        };
        if done {
            break;
        }
        let s = &seeds[execs % seeds.len()].1;
        let o = &seeds[rng.below(seeds.len())].1;
        let mut m = mutate(&mut rng, s, o);
        // A mutant of a mutant now and then, to get past the first framing check.
        if rng.below(3) == 0 {
            m = mutate(&mut rng, &m, o);
        }
        let r = std::panic::catch_unwind(|| body(&m));
        decoded += usize::from(r.as_ref().is_ok_and(|&n| n > 0));
        if r.is_err() {
            let path = std::env::temp_dir().join(format!("fin-fuzz-{target}-{execs}"));
            std::fs::write(&path, &m).unwrap();
            panic!(
                "{target}: mutant {execs} failed; input in {}",
                path.display()
            );
        }
        execs += 1;
    }
    eprintln!(
        "{target}: {execs} executions in {:.1} s, {decoded} output frames",
        start.elapsed().as_secs_f64()
    );
    // The pass reaches the state machines, not only the framing checks.
    assert!(
        decoded * 10 >= execs,
        "{target}: {decoded} of {execs} mutants decoded a frame"
    );
}

#[test]
fn vp9_mutants_replay_clean() {
    mutation_pass("stateless_vp9", &vp9(), 1500, run_vp9);
}

#[test]
fn av1_mutants_replay_clean() {
    mutation_pass("stateless_av1", &av1_seeds().unwrap(), 1500, run_av1);
}

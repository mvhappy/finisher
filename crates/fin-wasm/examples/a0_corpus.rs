//! The A0 corpus for the Node run of the worklet module (`tests/node/a0.mjs`, 6F Task 7).
//!
//! - `a0_corpus sources <dir>` writes, per plan, `<name>.plan.json` (the `AudioPlan`) and one
//!   `<name>.<asset>.f32` per source (its generated canonical PCM, planar little-endian `f32`:
//!   `L` then `R` for stereo), and `index.json` (`{cases: [{name, frames, sources: [{asset,
//!   channels, frames}]}]}`).
//! - `a0_corpus verify <dir>` reads each plan's `<name>.out.f32` (the worklet's mix, planar `L`
//!   then `R`), applies the plan's master stage (the export's limiter, which the preview does
//!   not run) natively, and compares the result's BLAKE3 (and peaks) with the committed A0
//!   hashes. Exit code 1 on any mismatch.

use std::path::{Path, PathBuf};

use fin_audio::channels::Canonical;
use fin_audio::testing::a0;
use fin_audio::{Limiter, Stereo, peaks, sample_at};
use fin_core::eval::AudioPlan;
use serde_json::{Value, json};

fn a0_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fin-audio/tests/a0")
}

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

fn corpus() -> Vec<(String, Value)> {
    let dir = a0_dir().join("plans");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|n| {
            (
                n.trim_end_matches(".json").to_string(),
                read_json(&dir.join(&n)),
            )
        })
        .collect()
}

fn le(x: &[f32]) -> Vec<u8> {
    x.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn total(plan: &AudioPlan) -> usize {
    (sample_at(plan.to).unwrap() - sample_at(plan.from).unwrap()) as usize
}

fn sources(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let mut cases = Vec::new();
    for (name, file) in corpus() {
        let plan: AudioPlan = serde_json::from_value(file["plan"].clone()).unwrap();
        std::fs::write(
            dir.join(format!("{name}.plan.json")),
            serde_json::to_vec(&plan).unwrap(),
        )
        .unwrap();
        let mut list = Vec::new();
        for (asset, c) in a0::sources(&file["sources"], 1_000) {
            let (channels, frames, bytes) = match &c {
                Canonical::Mono(m) => (1, m.len(), le(m)),
                Canonical::Stereo(s) => (2, s.len(), [le(&s.l), le(&s.r)].concat()),
            };
            std::fs::write(dir.join(format!("{name}.{asset}.f32")), bytes).unwrap();
            list.push(json!({"asset": asset, "channels": channels, "frames": frames}));
        }
        cases.push(json!({"name": name, "frames": total(&plan), "sources": list}));
    }
    let index = json!({ "cases": cases });
    std::fs::write(
        dir.join("index.json"),
        serde_json::to_vec_pretty(&index).unwrap(),
    )
    .unwrap();
}

fn verify(dir: &Path) -> bool {
    let expected = read_json(&a0_dir().join("expected.json"));
    let mut ok = true;
    for (name, file) in corpus() {
        let plan: AudioPlan = serde_json::from_value(file["plan"].clone()).unwrap();
        let n = total(&plan);
        let path = dir.join(format!("{name}.out.f32"));
        let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let x: Vec<f32> = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        assert_eq!(x.len(), 2 * n, "{name}: the worklet's output length");
        let mut out = Stereo {
            l: x[..n].to_vec(),
            r: x[n..].to_vec(),
        };
        if let Some(db) = file["master"]["limiterDbtp"].as_f64() {
            // In the A0 test's blocks (the limiter is block-length invariant).
            let mut lim = Limiter::new(db);
            let mut done = Stereo::default();
            for i in (0..n).step_by(1_000) {
                let j = (i + 1_000).min(n);
                let mut b = Stereo {
                    l: out.l[i..j].to_vec(),
                    r: out.r[i..j].to_vec(),
                };
                lim.process(&mut b);
                done.l.extend_from_slice(&b.l);
                done.r.extend_from_slice(&b.r);
            }
            lim.finish(&mut done);
            out = done;
        }
        let bytes: Vec<u8> = out
            .l
            .iter()
            .zip(&out.r)
            .flat_map(|(l, r)| [l.to_le_bytes(), r.to_le_bytes()])
            .flatten()
            .collect();
        let got = blake3::hash(&bytes).to_hex().to_string();
        let want = &expected["plans"][&name];
        let mut good = want["blake3"].as_str() == Some(got.as_str());
        if file["master"]["peaks"].as_bool() == Some(true) {
            let p = blake3::hash(&peaks(&out).to_bytes()).to_hex().to_string();
            good &= want["peaks"].as_str() == Some(p.as_str());
        }
        println!(
            "{} {name}{}",
            if good { "ok  " } else { "FAIL" },
            if good {
                String::new()
            } else {
                format!(": {got}")
            }
        );
        ok &= good;
    }
    ok
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("sources"), Some(dir)) => sources(Path::new(dir)),
        (Some("verify"), Some(dir)) => {
            if !verify(Path::new(dir)) {
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("usage: a0_corpus sources|verify <dir>");
            std::process::exit(2);
        }
    }
}

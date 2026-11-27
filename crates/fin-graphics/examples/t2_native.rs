//! T2's native side and its comparison (6F Task 18, Decision 20; spec §13.2 T2).
//!
//! `t2_native [OUT]` draws every case of the generated corpus (`fin_graphics::lottie::t2`) with
//! native thorvg as the look's worker does (`Template::load` of the pass's JSON, `set_slots` of
//! its slot document, `render` of the frame at the size) and writes, in `OUT` (default
//! `$CARGO_TARGET_DIR/t2/native`, else `target/t2/native`): `<case>.rgba` (premultiplied RGBA8,
//! thorvg's answer), each pass's `<template>.<pass>.json` and `.slots.json`, and `manifest.json`
//! (the corpus version, thorvg's version, and per case its template, pass, features, frame,
//! size, files and BLAKE3). The harness (`packages/preview/harness/specs/t2.spec.ts`) draws the
//! same cases with dotlottie-web and writes its raw buffers (straight RGBA8) to a folder of its
//! own.
//!
//! `t2_native compare NATIVE WEB` compares in straight RGBA, as dotlottie-web hands its frames out
//! (Decision 20 (2), owner 2026-11-27): each native frame is un-premultiplied with thorvg's own
//! rule (`quality::unpremultiply_rgba8_thorvg`, the one behind dotlottie-web's straight buffer)
//! and compared with the web buffer as it is: PSNR over all four channels
//! (`quality::psnr_rgba8`), max |Δ|, the share of samples with |Δ| > 2, byte-identical or not.
//! It writes `WEB/report.json` (every frame, the minimum, the byte-identical count and whether
//! every frame is, per-feature minima, the failing cases under 60 dB) and prints a summary; it
//! exits 0 when every case was compared (the gate is the spec's), 2 when a file is missing or of
//! the wrong size.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fin_graphics::lottie::Template;
use fin_graphics::lottie::t2::{self, T2_CORPUS_VERSION};
use fin_media::quality::{psnr_rgba8, unpremultiply_rgba8_thorvg};
use serde_json::{Value, json};

/// Spec §13.2 T2: every frame at least this (Owner question 2).
const THRESHOLD_DB: f64 = 60.0;

fn default_out() -> PathBuf {
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| PathBuf::from("target"), PathBuf::from);
    target.join("t2").join("native")
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn render(out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let corpus = t2::templates().map_err(|e| e.to_string())?;
    let mut cases = Vec::new();
    let started = std::time::Instant::now();
    for t in &corpus {
        let mut drawn: Vec<Vec<Vec<u8>>> = Vec::new();
        for p in &t.passes {
            let stem = format!("{}.{}", t.name, p.name);
            write(&out.join(format!("{stem}.json")), &p.json)?;
            let slots_file = p.slots.as_ref().map(|_| format!("{stem}.slots.json"));
            if let (Some(f), Some(s)) = (&slots_file, &p.slots) {
                write(&out.join(f), s.as_bytes())?;
            }
            let mut tpl = Template::load(&p.json).map_err(|e| format!("{stem}: {e}"))?;
            if let Some(s) = &p.slots {
                tpl.set_slots(s).map_err(|e| format!("{stem} slots: {e}"))?;
            }
            let mut pass_frames = Vec::new();
            for &(label, frame) in &t.frames {
                for size in t2::SIZES {
                    let c = t2::Case {
                        template: t,
                        pass: p,
                        label,
                        frame,
                        size,
                    };
                    let name = c.name();
                    let rgba = tpl
                        .render(frame, size)
                        .map_err(|e| format!("{name}: {e}"))?;
                    write(&out.join(format!("{name}.rgba")), &rgba)?;
                    cases.push(json!({
                        "name": name, "template": t.name, "pass": p.name, "label": label,
                        "features": t.features.iter().map(|f| format!("{f:?}")).collect::<Vec<_>>(),
                        "set": p.set.iter().map(|k| format!("{k:?}")).collect::<Vec<_>>(),
                        "frame": frame, "width": size.width, "height": size.height,
                        "json": format!("{stem}.json"), "slots": slots_file,
                        "blake3": blake3::hash(&rgba).to_hex().to_string(),
                    }));
                    pass_frames.push(rgba);
                }
            }
            drawn.push(pass_frames);
        }
        // A second pass's non-default values must be drawn: some frame differs from the default's.
        if let [base, second] = drawn.as_slice()
            && base == second
        {
            return Err(format!(
                "{}: the slot pass draws exactly the default pass",
                t.name
            ));
        }
        // Every frame of a template is drawn: none is fully transparent at every size.
        if drawn[0]
            .iter()
            .all(|f| f.iter().skip(3).step_by(4).all(|a| *a == 0))
        {
            return Err(format!("{}: draws nothing", t.name));
        }
    }
    let manifest = json!({
        "corpusVersion": T2_CORPUS_VERSION, "thorvg": fin_graphics::lottie::THORVG_VERSION,
        "thresholdDb": THRESHOLD_DB, "cases": cases,
    });
    write(
        &out.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).unwrap().as_bytes(),
    )?;
    eprintln!(
        "t2_native: {} cases in {:.1} s → {}",
        cases.len(),
        started.elapsed().as_secs_f64(),
        out.display()
    );
    Ok(())
}

fn compare(native: &Path, web: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(native.join("manifest.json"))
        .map_err(|e| format!("{}: {e}", native.display()))?;
    let manifest: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    let (mut min, mut identical) = (f64::INFINITY, 0usize);
    let mut by_feature: BTreeMap<String, (f64, u32, usize)> = BTreeMap::new();
    for c in manifest["cases"]
        .as_array()
        .ok_or("manifest without cases")?
    {
        let name = c["name"].as_str().ok_or("a case without a name")?;
        let mut a = std::fs::read(native.join(format!("{name}.rgba")))
            .map_err(|e| format!("native {name}: {e}"))?;
        let b = std::fs::read(web.join(format!("{name}.rgba")))
            .map_err(|e| format!("web {name}: {e}"))?;
        if a.len() != b.len() {
            return Err(format!("{name}: native {} bytes, web {}", a.len(), b.len()));
        }
        unpremultiply_rgba8_thorvg(&mut a);
        let db = psnr_rgba8(&a, &b);
        let max = a
            .iter()
            .zip(&b)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        let over2 = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x.abs_diff(**y) > 2)
            .count() as f64
            / a.len() as f64;
        let same = a == b;
        identical += usize::from(same);
        min = min.min(db);
        for f in c["features"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(c["set"].as_array().into_iter().flatten())
        {
            let e = by_feature
                .entry(f.as_str().unwrap_or("?").to_string())
                .or_insert((f64::INFINITY, 0, 0));
            e.0 = e.0.min(db);
            e.1 = e.1.max(u32::from(max));
            e.2 += usize::from(db < THRESHOLD_DB);
        }
        rows.push(json!({ "name": name, "template": c["template"], "features": c["features"], "psnrDb": finite(db), "maxDelta": max, "over2Share": over2, "identical": same }));
    }
    let failing: Vec<&Value> = rows
        .iter()
        .filter(|r| r["psnrDb"].as_f64().is_some_and(|d| d < THRESHOLD_DB))
        .collect();
    let features: BTreeMap<_, _> = by_feature
        .into_iter()
        .map(|(f, (db, max, fails))| {
            (
                f,
                json!({ "minPsnrDb": finite(db), "maxDelta": max, "failing": fails }),
            )
        })
        .collect();
    let report = json!({
        "corpusVersion": manifest["corpusVersion"], "thorvg": manifest["thorvg"], "thresholdDb": THRESHOLD_DB,
        "compared": "straight", "frames": rows.len(), "minPsnrDb": finite(min), "identical": identical,
        "pixelIdentical": identical == rows.len(), "pass": failing.is_empty(),
        "features": features, "failing": failing, "cases": rows,
    });
    write(
        &web.join("report.json"),
        serde_json::to_string_pretty(&report).unwrap().as_bytes(),
    )?;
    Ok(report)
}

/// PSNR as JSON: `null` for an infinite (byte-equal) frame.
fn finite(db: f64) -> Value {
    if db.is_finite() {
        json!(db)
    } else {
        Value::Null
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.as_slice() {
        [mode, native, web] if mode == "compare" => compare(Path::new(native), Path::new(web)).map(|r| {
            let summary = json!({ "frames": r["frames"], "minPsnrDb": r["minPsnrDb"], "identical": r["identical"], "pixelIdentical": r["pixelIdentical"], "pass": r["pass"], "features": r["features"] });
            println!("{}", serde_json::to_string_pretty(&summary).unwrap());
        }),
        [] => render(&default_out()),
        [out] if !out.starts_with('-') => render(Path::new(out)),
        _ => Err("usage: t2_native [OUT] | t2_native compare NATIVE WEB".into()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("t2_native: {e}");
            ExitCode::from(2)
        }
    }
}

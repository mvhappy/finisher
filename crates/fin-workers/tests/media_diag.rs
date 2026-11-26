//! The `media` family's diagnostics (6A plan Task 14): the `media` object of `job.done`
//! (`LookStats.media`), `media.capabilities` and `render.stats`, driven over the envelope as a
//! host drives the worker. With `start.diagnostics` off the family sends nothing and builds
//! nothing; with it on every payload decodes as its registered kind and holds no path and no
//! adapter or driver name.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use fin_core::events::payloads::AdapterPinSource;
use fin_core::events::{decode_payload, kind};
use fin_jobs::HostMsg;
use fin_media::jobs::{LookResult, MediaCapabilities};
use media_support::{Fixture, av1_decoder, gpu_or_skip, host_env, r};
use serde_json::json;
use support::{Job, Proc, Run, no_calls, spawn_with};

/// A worker as the capability probe's runs: no pin but the run's own (the probe is what pins).
fn warm_worker() -> Proc {
    let mut p = spawn_with(&["media", "--warm"], &host_env());
    p.hello();
    p
}

fn look(p: &mut Proc, job: &Job, params: &fin_media::jobs::LookParams, diagnostics: bool) -> Run {
    let mut start = job.start(
        "media.look",
        serde_json::to_value(params).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    start.diagnostics = diagnostics;
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

fn caps(p: &mut Proc, job: &Job, diagnostics: bool) -> Run {
    let mut start = job.start("media.capabilities", json!({}), &[]);
    start.diagnostics = diagnostics;
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

fn result(run: &Run) -> LookResult {
    serde_json::from_value(run.result().clone()).unwrap()
}

/// Every diag payload decodes as its kind (the journal's own decode).
fn decodes(run: &Run) {
    for (k, v) in run.events.iter().filter_map(|e| match e {
        support::Ev::Diag(k, v) => Some((k, v)),
        _ => None,
    }) {
        // `media.capabilities` is `kv` 4 (6C Tasks 15 and 17: audio profile rows); `render.stats`
        // is 1.
        let kv = if k == "media.capabilities" { 4 } else { 1 };
        let spec = kind(k, kv).unwrap_or_else(|| panic!("{k} is not a v{kv} kind"));
        decode_payload(spec, v).unwrap_or_else(|e| panic!("{k}: {e}: {v}"));
    }
}

#[test]
fn diagnostics_off_sends_nothing_and_builds_no_media_object() {
    if !gpu_or_skip("diagnostics_off_sends_nothing_and_builds_no_media_object") {
        return;
    }
    let fx = Fixture::new();
    let mut p = warm_worker();
    let run = look(&mut p, &fx.job(None), &fx.params(&[r("0"), r("1")]), false);
    assert_eq!(result(&run).frames.len(), 2);
    assert!(result(&run).stats.media.is_none());
    assert!(
        !run.result()["stats"]
            .as_object()
            .unwrap()
            .contains_key("media")
    );
    let run = caps(&mut p, &Job::new(), false);
    assert!(run.result()["gpu"].is_object());
    let all: Vec<_> = run
        .events
        .iter()
        .filter(|e| matches!(e, support::Ev::Diag(..)))
        .collect();
    assert!(all.is_empty(), "{all:?}");
    // A second look after the first two: still nothing, and nothing left over to flush.
    let run = look(&mut p, &fx.job(None), &fx.params(&[r("1")]), false);
    assert!(
        !run.events
            .iter()
            .any(|e| matches!(e, support::Ev::Diag(..)))
    );
}

#[test]
fn a_look_reports_its_media_object_and_stage_timings() {
    if !gpu_or_skip("a_look_reports_its_media_object_and_stage_timings") {
        return;
    }
    let fx = Fixture::new();
    let mut p = warm_worker();
    let params = fx.params(&[r("0"), r("1/3")]);
    let run = look(&mut p, &fx.job(None), &params, true);
    decodes(&run);
    let res = result(&run);
    let media = res.stats.media.expect("a media object with diagnostics on");
    let (decoder, _, hw) = av1_decoder();
    assert_eq!(media.codec.as_str(), "av1");
    assert_eq!(media.backend.as_str(), decoder);
    assert_eq!(media.hw, hw);
    assert_eq!(media.frames, 2);
    assert!(!media.cache_hit, "the first look opened its source");
    assert_eq!(media.copy_path, fin_core::events::payloads::CopyPath::Copy);
    assert!(media.rt_factor_milli > 0, "{media:?}");
    // 320×180 fits the smallest bucket.
    assert_eq!(
        media.resolution,
        fin_core::events::payloads::ResolutionBucket::Sd
    );
    let stats = run.diags("render.stats");
    let phases: Vec<(&str, &str, u64)> = stats
        .iter()
        .map(|s| {
            (
                s["phase"].as_str().unwrap(),
                s["backend"].as_str().unwrap(),
                s["histogram"]["count"].as_u64().unwrap(),
            )
        })
        .collect();
    let gpu = res.adapter.backend.as_str();
    assert!(phases.contains(&("decode", decoder, 2)), "{phases:?}");
    assert!(phases.contains(&("composite", gpu, 2)), "{phases:?}");
    assert!(phases.contains(&("readback", gpu, 2)), "{phases:?}");
    for s in &stats {
        assert_eq!(s["histogram"]["windowMs"], 60_000);
        assert_eq!(s["histogram"]["start"].as_u64().unwrap() % 60_000, 0);
    }
    // The same source again on the same warm worker: a cache hit, and the stats are only
    // what that job measured.
    let again = look(&mut p, &fx.job(None), &params, true);
    decodes(&again);
    let media = result(&again).stats.media.unwrap();
    assert!(media.cache_hit, "{media:?}");
    let total: u64 = again
        .diags("render.stats")
        .iter()
        .filter(|s| s["phase"] == "readback")
        .map(|s| s["histogram"]["count"].as_u64().unwrap())
        .sum();
    assert_eq!(total, 2);
}

#[test]
fn a_look_that_decodes_nothing_says_none() {
    if !gpu_or_skip("a_look_that_decodes_nothing_says_none") {
        return;
    }
    let fx = Fixture::new();
    let mut p = warm_worker();
    // 5/2 s is on the H.264 clip, which this build cannot decode: skipped, nothing decoded.
    let run = look(&mut p, &fx.job(None), &fx.params(&[r("5/2")]), true);
    let res = result(&run);
    assert_eq!(res.skipped.len(), 1);
    let media = res.stats.media.unwrap();
    assert_eq!(
        (media.codec.as_str(), media.backend.as_str()),
        ("none", "none")
    );
    assert!(!media.hw && !media.cache_hit);
    assert!(
        run.diags("render.stats")
            .iter()
            .all(|s| s["phase"] != "decode")
    );
}

/// #133: the look's `media.hw` is the decoder that opened, not the first candidate's. A fake
/// hardware AV1 decoder whose `open` fails goes first (test-hooks), under a name this platform
/// has no real decoder of; the job avoids the OS's own AV1 decoders (VideoToolbox on Apple M3
/// and later, Media Foundation's on Windows), so dav1d opens next and the look says so.
#[test]
fn a_looks_hw_is_the_decoder_that_opened() {
    if !gpu_or_skip("a_looks_hw_is_the_decoder_that_opened") {
        return;
    }
    let fake = if cfg!(target_os = "macos") {
        "mf-ms"
    } else {
        "videotoolbox"
    };
    let avoid: Vec<_> = ["videotoolbox", "mf-ms", "d3d11va"]
        .into_iter()
        .filter(|b| *b != fake)
        .map(|b| json!({ "backend": b, "codec": "av1" }))
        .collect();
    let mut env = host_env();
    env.push(("FIN_TEST_FAKE_DECODER", format!("{fake}:av1:failOpen")));
    let mut p = spawn_with(&["media", "--warm"], &env);
    p.hello();
    let fx = Fixture::new();
    let job = fx.job(None);
    let mut start = job.start(
        "media.look",
        serde_json::to_value(fx.params(&[r("0")])).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    start.diagnostics = true;
    start.job.extra = Some(json!({ "avoid": { "decoders": avoid } }));
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    let res = result(&run);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    let media = res.stats.media.expect("a media object with diagnostics on");
    assert_eq!(
        (media.codec.as_str(), media.backend.as_str(), media.hw),
        ("av1", "dav1d", false),
        "{media:?}"
    );
}

#[test]
fn capabilities_name_the_gpu_by_numbers_only() {
    if !gpu_or_skip("capabilities_name_the_gpu_by_numbers_only") {
        return;
    }
    let mut p = warm_worker();
    let run = caps(&mut p, &Job::new(), true);
    decodes(&run);
    let answer: MediaCapabilities = serde_json::from_value(run.result().clone()).unwrap();
    let sent = run.diags("media.capabilities");
    assert_eq!(sent.len(), 1);
    let event = sent[0];
    let gpu = answer.gpu.expect("an adapter");
    // The Windows validation of the probe path reads every probe's choice from this line
    // (`--nocapture`); `pinSource` as the answer spells it.
    eprintln!(
        "caps adapter: backend={} device=0x{:x} vendor=0x{:x} adaptersSeen={} pick={:?} pinned={} pinSource={}",
        gpu.backend,
        gpu.device,
        gpu.vendor,
        gpu.adapters_seen,
        gpu.pick,
        gpu.pinned,
        json!(gpu.pin_source).as_str().unwrap_or("?")
    );
    assert_eq!(event["gpu"]["vendorId"], gpu.vendor);
    assert_eq!(event["gpu"]["deviceId"], gpu.device);
    assert_eq!(event["gpu"]["software"], gpu.software);
    assert_eq!(event["gpu"]["backend"], gpu.backend.as_str());
    assert_eq!(event["gpu"]["adaptersSeen"], gpu.adapters_seen);
    // The capability probe pins what it found (the best of up to three enumerations), which
    // `finisherd` passes on as `FIN_GPU_ADAPTER`; `software` ignores pins.
    let software = std::env::var("FIN_GPU").as_deref() == Ok("software");
    let pinned_by_env =
        std::env::var("FIN_GPU_ADAPTER").is_ok_and(|v| !v.is_empty() && v != "none");
    let want = match (software, pinned_by_env) {
        (true, _) => (false, AdapterPinSource::None),
        (false, true) => (true, AdapterPinSource::Env),
        // A CPU adapter (lavapipe under `auto` on a host without a GPU) is never pinned.
        (false, false) if gpu.software => (false, AdapterPinSource::None),
        (false, false) => (true, AdapterPinSource::Probe),
    };
    assert_eq!((gpu.pinned, gpu.pin_source), want, "{gpu:?}");
    assert_eq!(event["gpu"]["pinned"], gpu.pinned);
    assert_eq!(event["gpu"]["pinSource"], json!(gpu.pin_source));
    assert_eq!(event["copyPath"], "copy");
    assert_eq!(event["sandbox"], "none");
    assert_eq!(event["renderVersion"], answer.worker.render_version);
    // v2: the answer's rows (a row per codec, profile and bit depth, each backend with its
    // direction), codes only.
    let rows = event["codecs"].as_array().unwrap();
    assert_eq!(rows.len(), answer.codecs.len());
    for (row, a) in rows.iter().zip(&answer.codecs) {
        // The journal's codec names are lower case (`prores`).
        let name = json!(a.codec).as_str().unwrap().to_lowercase();
        assert_eq!(row["codec"], name.as_str());
        assert_eq!(
            (&row["decode"], &row["encode"]),
            (&json!(a.decode), &json!(a.encode))
        );
        let names: Vec<_> = a.backends.iter().map(|b| json!(b.name)).collect();
        let sent: Vec<_> = row["backends"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["name"].clone())
            .collect();
        assert_eq!(sent, names);
        let codes: Vec<_> = a.guidance.iter().map(|g| json!(g.code)).collect();
        let sent: Vec<_> = (row["guidance"].as_array().into_iter().flatten())
            .map(|g| g["code"].clone())
            .collect();
        assert_eq!(sent, codes);
    }
    let av1: Vec<_> = rows.iter().filter(|c| c["codec"] == "av1").collect();
    assert_eq!(av1.len(), 2, "{rows:?}");
    let (decoder, _, _) = av1_decoder();
    for row in av1 {
        assert_eq!(row["profile"], "main");
        let b = row["backends"].as_array().unwrap();
        assert_eq!(b[0]["name"], decoder);
        assert!(b.contains(
            &json!({ "name": "dav1d", "class": "software", "direction": "decode", "hw": false })
        ));
        assert!(b.contains(
            &json!({ "name": "svt-av1", "class": "software", "direction": "encode", "hw": false })
        ));
    }
    let h264 = rows.iter().find(|c| c["codec"] == "h264").unwrap();
    let svt = json!({ "backend": "svt-av1", "class": "software", "codec": "av1", "hw": false, "intraOnly": false });
    if cfg!(target_os = "linux") {
        assert_eq!(h264["decode"], "none");
        assert_eq!(
            h264["guidance"],
            // Decoding and exporting H.264 both take the codec plugin on Linux (6B-2 Task 10).
            json!([{ "code": "codecPlugin" }, { "code": "codecPlugin" }])
        );
        assert_eq!(event["encoders"], json!([svt]));
        // Linux AAC is built (6C), so its row has backends and no guidance (residual 19).
        let aac = &event["audio"][0];
        assert_eq!(
            (&aac["codec"], &aac["decode"], &aac["encode"]),
            (&json!("aac"), &json!("sw"), &json!("sw"))
        );
        assert!(aac.get("guidance").is_none(), "{aac}");
        // HE-AAC is the codec plugin's on Linux (6C Task 17).
        assert_eq!(
            event["audio"][1],
            json!({ "codec": "aac", "profile": "heAac", "decode": "none", "encode": "none",
                     "backends": [], "guidance": [{ "code": "codecPlugin" }] })
        );
    }
    if cfg!(target_os = "macos") {
        assert_eq!(
            (&h264["decode"], &h264["encode"]),
            (&json!("hw"), &json!("hw"))
        );
        let vt = &event["encoders"][0];
        assert_eq!(
            (&vt["backend"], &vt["codec"], &vt["hw"]),
            (&json!("videotoolbox"), &json!("h264"), &json!(true))
        );
        assert!(vt["sessionLimit"].as_u64().is_some_and(|n| n >= 1), "{vt}");
        assert!(event["encoders"].as_array().unwrap().contains(&svt));
        // AAC is AudioToolbox's (6C Task 15): LC both ways, HE-AAC decode only.
        let at =
            |d: &str| json!({ "name": "audiotoolbox", "class": "os", "direction": d, "hw": false });
        assert_eq!(
            event["audio"][0],
            json!({ "codec": "aac", "decode": "sw", "encode": "sw",
                     "backends": [at("decode"), at("encode")] })
        );
        assert_eq!(
            event["audio"][1],
            json!({ "codec": "aac", "profile": "heAac", "decode": "sw", "encode": "none",
                     "backends": [at("decode")] })
        );
    }
    // Neither the adapter's name nor a path is in anything the family sent.
    let text = event.to_string();
    assert!(!text.contains(&gpu.name), "{text}");
    assert!(!text.contains('/') && !text.contains('\\'), "{text}");
}

#[test]
fn nothing_sent_holds_a_path_a_project_name_or_an_adapter_name() {
    if !gpu_or_skip("nothing_sent_holds_a_path_a_project_name_or_an_adapter_name") {
        return;
    }
    let fx = Fixture::new();
    let job = fx.job(None);
    let mut p = warm_worker();
    let run = look(&mut p, &job, &fx.params(&[r("0"), r("1")]), true);
    let res = result(&run);
    let mut sent = String::new();
    for e in &run.events {
        if let support::Ev::Diag(_, v) = e {
            sent.push_str(&v.to_string());
        }
    }
    sent.push_str(&serde_json::to_string(&res.stats.media).unwrap());
    assert!(!sent.is_empty());
    for banned in [
        res.adapter.name.as_str(),
        fx.dir.path().to_str().unwrap(),
        job.out().to_str().unwrap(),
        "look-0",
    ] {
        assert!(!sent.contains(banned), "{banned:?} in {sent}");
    }
}

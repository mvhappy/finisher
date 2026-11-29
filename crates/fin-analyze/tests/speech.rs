//! The speech analyzer's pipeline (plan 8C Task 12) over the fake host side and synthetic
//! posteriors ([`fake`]; design ruling option C: `fin-plugin-test`'s fake host serves no
//! `plugin.analyze` job until Task 26's analyzer profile).

mod fake;

use std::time::Duration;

use fin_analyze::pcm;
use fin_analyze::progress::{self, Phase};
use fin_analyze::speech::{
    self, CORRECTOR_NAME, NONE, OUTPUT, Options, PARAKEET, START_CORRECTOR, StartCorrector,
    WAV2VEC2, WHISPER,
};
use fin_core::analysis::{Transcript, WordTiming};
use fin_plugin_api::protocol::{AnalyzeResult, PluginError};
use fin_speech::boundary::Boundary;
use fin_speech::boundary::gbt::{Model, Node};
use fin_speech::vad;
use fin_speech::verbalise::Lang;
use serde_json::{Value, json};

use fake::{FakeIo, MIN, Signal, Synthetic, job};

/// The pipeline rows' options: raw CTC starts (`Identity`), so their synthetic posteriors pin
/// the pipeline's own times; the shipped start model has its rows below
/// (`shipped_start_model_moves_starts` and the refusals).
fn opts() -> Options {
    Options {
        tick: Duration::from_millis(20),
        corrector: StartCorrector::Identity,
        ..Options::default()
    }
}

/// The package's start model, as the job's `pkg` handle serves it.
const SHIPPED: &[u8] =
    include_bytes!("../../../resources/plugins/bundled/speech/data/boundary-start-v1.bin");
const SHIPPED_PATH: &str = "data/boundary-start-v1.bin";

fn run_with(
    io: &mut FakeIo,
    e: &mut Synthetic,
    duration_ms: u64,
    language: Option<&str>,
    params: Value,
    o: Options,
) -> Result<AnalyzeResult, PluginError> {
    speech::run(io, e, &job(duration_ms, language, params), o)
}

fn run(
    duration_ms: u64,
    bursts: &[(u64, u64)],
    language: Option<&str>,
) -> (FakeIo, Synthetic, Result<AnalyzeResult, PluginError>) {
    let mut io = FakeIo::new(Signal::new(duration_ms, bursts));
    let mut e = Synthetic::default();
    let r = run_with(&mut io, &mut e, duration_ms, language, json!({}), opts());
    (io, e, r)
}

fn transcript(io: &FakeIo) -> Transcript {
    serde_json::from_slice(&io.outputs[OUTPUT]).unwrap()
}

/// Bursts of `len_ms` every `every_ms` from `from_ms`, `n` of them.
fn bursts(from_ms: u64, every_ms: u64, len_ms: u64, n: u64) -> Vec<(u64, u64)> {
    (0..n)
        .map(|k| (from_ms + k * every_ms, from_ms + k * every_ms + len_ms))
        .collect()
}

#[test]
fn pages_pcm_by_30_minutes() {
    let duration = 75 * MIN;
    let speech = [
        (10_000, 12_000),
        (40 * MIN, 40 * MIN + 2_500),
        (74 * MIN, 74 * MIN + 3_000),
    ];
    let (io, e, r) = run(duration, &speech, Some("en"));
    r.unwrap();
    // Pass 1: the whole input, in order, 30 minutes a page.
    assert_eq!(
        io.ranges[..3],
        [(0, 30 * MIN), (30 * MIN, 60 * MIN), (60 * MIN, 75 * MIN)]
    );
    // Pass 2: only the three chunks' windows (chunk ± 1 s), one page each.
    let pass2 = &io.ranges[3..];
    assert_eq!(pass2.len(), 3, "{pass2:?}");
    for (&(from, to), &(a, b)) in pass2.iter().zip(&speech) {
        assert!(
            from <= a.saturating_sub(1_000) + 40 && from + 1_100 >= a,
            "{from} for {a}"
        );
        assert!(to >= b + 1_000 - 40 && to <= duration, "{to} for {b}");
    }
    // The VAD heard every window once, its state reset only at the start.
    assert_eq!(
        e.probs.len() as u64,
        vad::windows_for_samples(duration * 16)
    );
    assert_eq!(e.vad_calls.iter().filter(|c| c.1).count(), 1);
    assert!(e.vad_calls[0].1);
    assert!(
        e.vad_calls
            .iter()
            .all(|c| c.0 % 512 == 0 || c == e.vad_calls.last().unwrap())
    );
    assert_eq!(e.asr_calls.len(), 3);
    let t = transcript(&io);
    assert_eq!(t.segments.len(), 3);
    assert!(t.words.iter().all(|w| w.timing == WordTiming::Aligned));
}

#[test]
fn paging_does_not_change_the_transcript() {
    let duration = 4 * MIN;
    let speech = bursts(3_000, 7_300, 2_200, 30);
    let (one, ..) = run(duration, &speech, Some("en"));
    let mut io = FakeIo::new(Signal::new(duration, &speech));
    let mut e = Synthetic::default();
    let small = Options {
        page_ms: 45_123,
        ..opts()
    };
    run_with(&mut io, &mut e, duration, Some("en"), json!({}), small).unwrap();
    assert!(io.ranges.len() > 6, "{:?}", io.ranges);
    assert_eq!(io.outputs[OUTPUT], one.outputs[OUTPUT]);
}

#[test]
fn writes_declared_size_and_hash() {
    let (io, _, r) = run(20_000, &[(2_000, 6_000), (9_000, 15_000)], Some("en"));
    let r = r.unwrap();
    assert_eq!(r.artifacts.len(), 1);
    let a = &r.artifacts[0];
    assert_eq!(a.kind.as_str(), "transcript");
    assert_eq!(a.file, OUTPUT);
    let bytes = &io.outputs[OUTPUT];
    assert_eq!(a.bytes, bytes.len() as u64);
    assert_eq!(a.content_blake3, blake3::hash(bytes).to_hex().to_string());
    r.check().unwrap();
    let t = transcript(&io);
    t.validate(20_000).unwrap();
    assert_eq!(t.language, "en");
    assert_eq!(t.models.asr, PARAKEET);
    assert_eq!(t.models.aligner, WAV2VEC2);
    assert_eq!(t.models.corrector, NONE);
    assert!(t.words.len() >= 6);
}

#[test]
fn progress_every_10s_under_slow_asr() {
    assert!(progress::INTERVAL <= Duration::from_secs(10));
    let mut io = FakeIo::new(Signal::new(30_000, &bursts(1_000, 9_000, 3_000, 3)));
    let mut e = Synthetic {
        asr_delay: Duration::from_millis(600),
        ..Synthetic::default()
    };
    let o = Options {
        tick: Duration::from_millis(40),
        ..opts()
    };
    run_with(&mut io, &mut e, 30_000, Some("en"), json!({}), o).unwrap();
    let reports = io.reports();
    // One asr call sleeps 15 intervals; the ticker filled every gap (with room for a loaded
    // host: any gap under the sleep proves it).
    let gap = reports.windows(2).map(|w| w[1].0 - w[0].0).max().unwrap();
    assert!(gap < Duration::from_millis(400), "a gap of {gap:?}");
    let during_asr = reports
        .iter()
        .filter(|(_, p)| p.phase == Phase::Asr)
        .count();
    assert!(
        during_asr >= e.asr_calls.len() * 5,
        "{during_asr} reports while the recogniser ran"
    );
    // Phases in order, done never past total, the last report the end.
    let order: Vec<Phase> = reports.iter().map(|(_, p)| p.phase).collect();
    let first = |ph: Phase| order.iter().position(|p| *p == ph).unwrap();
    assert!(first(Phase::Vad) < first(Phase::Asr));
    assert!(first(Phase::Asr) < first(Phase::Align));
    assert!(first(Phase::Align) < first(Phase::Assemble));
    assert!(reports.iter().all(|(_, p)| p.done <= p.total));
    let last = reports.last().unwrap().1;
    assert_eq!((last.phase, last.done, last.total), (Phase::Assemble, 1, 1));
    assert_eq!(Phase::Vad.name(), "vad");
}

#[test]
fn language_forced_from_input() {
    let (io, e, r) = run(12_000, &[(1_000, 4_000), (6_000, 9_000)], Some("de"));
    r.unwrap();
    assert!(e.detect.is_empty(), "detected although the input names de");
    assert!(!e.asr_calls.is_empty());
    assert!(e.asr_calls.iter().all(|c| c.lang == Lang::De));
    let t = transcript(&io);
    assert_eq!(
        (t.language.as_str(), t.models.asr.as_str()),
        ("de", WHISPER)
    );
    // A regional tag is kept as given, its primary subtag picks the model.
    let (io, e, r) = run(5_000, &[(1_000, 3_000)], Some("pt-BR"));
    r.unwrap();
    assert!(e.asr_calls.iter().all(|c| c.lang == Lang::Pt));
    assert_eq!(transcript(&io).language, "pt-BR");
}

#[test]
fn unsupported_language_refused() {
    let (io, e, r) = run(5_000, &[(1_000, 3_000)], Some("ja"));
    let err = r.unwrap_err();
    assert_eq!(err.code, "ANALYSIS_LANGUAGE_UNSUPPORTED");
    assert_eq!(err.details["language"], "ja");
    assert_eq!(
        err.details["supported"],
        json!(["en", "uk", "de", "es", "fr", "pt"])
    );
    // Refused before any work.
    assert!(io.ranges.is_empty() && e.vad_calls.is_empty());
    assert!(io.outputs.is_empty());
    // A detected language outside the six is refused the same way.
    let mut io = FakeIo::new(Signal::new(5_000, &[(1_000, 3_000)]));
    let mut e = Synthetic {
        detected: Some("ja".into()),
        ..Synthetic::default()
    };
    let err = run_with(&mut io, &mut e, 5_000, None, json!({}), opts()).unwrap_err();
    assert_eq!(err.code, "ANALYSIS_LANGUAGE_UNSUPPORTED");
    assert_eq!(err.details["language"], "ja");
    assert!(e.asr_calls.is_empty() && io.outputs.is_empty());
}

#[test]
fn malformed_language_tag_refused_up_front() {
    for tag in ["EN", "en_US", "en-", "e", "en--GB"] {
        let (io, e, r) = run(5_000, &[(1_000, 3_000)], Some(tag));
        let err = r.unwrap_err();
        assert_eq!(
            (err.code.as_str(), err.details["reason"].as_str()),
            ("INVALID_REQUEST", Some("language")),
            "{tag}"
        );
        assert!(io.ranges.is_empty() && e.vad_calls.is_empty(), "{tag}");
    }
}

#[test]
fn detection_over_first_30s_of_speech() {
    // 10 bursts of 5 s, 5 s apart: 50 s of speech from 2 s on.
    let speech = bursts(2_000, 10_000, 5_000, 10);
    let (io, e, r) = run(110_000, &speech, None);
    r.unwrap();
    // Exactly 30 s of speech (the regions' samples, in order), heard once.
    assert_eq!(e.detect, vec![30 * 16_000]);
    // Asked region by region after pass 1.
    let pass1 = pcm::pass1_pages(110_000, pcm::PAGE_MS).len();
    let detect: Vec<(u64, u64)> = io.ranges[pass1..]
        .iter()
        .copied()
        .take_while(|r| r.1 - r.0 < 6_000)
        .collect();
    // Five whole regions (the bursts, on the VAD's 32 ms windows, and their pads), then the
    // start of the sixth: 30 s in all.
    assert_eq!(detect.len(), 6, "{:?}", io.ranges);
    assert_eq!(detect.iter().map(|r| r.1 - r.0).sum::<u64>(), 30_000);
    let last = *detect.last().unwrap();
    assert!(last.0 >= 51_900 && last.1 < 57_000, "{last:?}");
    assert!(e.asr_calls.iter().all(|c| c.lang == Lang::En));
    let t = transcript(&io);
    assert_eq!(
        (t.language.as_str(), t.models.asr.as_str()),
        ("en", PARAKEET)
    );
    // The detected language picks whisper for the others.
    let mut io = FakeIo::new(Signal::new(20_000, &[(1_000, 6_000)]));
    let mut e = Synthetic {
        detected: Some("uk".into()),
        ..Synthetic::default()
    };
    run_with(&mut io, &mut e, 20_000, None, json!({}), opts()).unwrap();
    // Under 30 s of speech: all of it, the one region the VAD found.
    let regions = vad::regions(&e.probs, 20_000 * 16, &vad::VadParams::default()).unwrap();
    assert_eq!(regions.len(), 1);
    let r = regions[0];
    assert_eq!(e.detect, vec![((r.end_ms - r.start_ms) * 16) as usize]);
    let t = transcript(&io);
    assert_eq!(
        (t.language.as_str(), t.models.asr.as_str()),
        ("uk", WHISPER)
    );
}

#[test]
fn empty_audio_gives_empty_valid_transcript() {
    // No samples at all: nothing is asked of the host.
    let (io, e, r) = run(0, &[], Some("en"));
    r.unwrap();
    assert!(io.ranges.is_empty() && e.vad_calls.is_empty());
    let t = transcript(&io);
    t.validate(0).unwrap();
    assert!(t.words.is_empty() && t.segments.is_empty() && t.silences.is_empty());
    assert_eq!(t.language, "en");
    assert_eq!(
        (t.models.asr.as_str(), t.models.aligner.as_str()),
        (NONE, NONE)
    );
    // Silence with no language: nothing to detect, the language undetermined.
    let (io, e, r) = run(8_000, &[], None);
    r.unwrap();
    assert!(e.detect.is_empty() && e.asr_calls.is_empty());
    let t = transcript(&io);
    t.validate(8_000).unwrap();
    assert!(t.words.is_empty());
    assert_eq!((t.language.as_str(), t.models.asr.as_str()), ("und", NONE));
}

#[test]
fn cancel_stops_between_chunks() {
    // Four 10 s bursts 10 s apart: one chunk each (two would pass 30 s).
    let speech = bursts(1_000, 20_000, 10_000, 4);
    let mut io = FakeIo::new(Signal::new(80_000, &speech));
    let mut e = Synthetic {
        cancel_at: Some((2, io.cancel.clone())),
        ..Synthetic::default()
    };
    let err = run_with(&mut io, &mut e, 80_000, Some("en"), json!({}), opts()).unwrap_err();
    assert_eq!(err.code, "JOB_CANCELLED");
    // The cancel came during the second chunk's recognition: it finished, nothing after it ran.
    assert_eq!((e.asr_calls.len(), e.align_calls), (2, 1));
    assert!(io.outputs.is_empty());
}

#[test]
fn cancel_stops_the_vad_between_pages() {
    let mut io = FakeIo::new(Signal::new(3 * MIN, &[]));
    io.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut e = Synthetic::default();
    let err = run_with(&mut io, &mut e, 3 * MIN, Some("en"), json!({}), opts()).unwrap_err();
    assert_eq!(err.code, "JOB_CANCELLED");
    assert!(io.ranges.is_empty() && e.vad_calls.is_empty());
}

#[test]
fn start_corrector_is_the_shipped_file() {
    // Task 24: starts take the package's start model; the analyzer's default reads it.
    assert_eq!(START_CORRECTOR, StartCorrector::File(SHIPPED_PATH));
    assert_eq!(Options::default().corrector, START_CORRECTOR);
}

/// One run with `file` served as the package's start model under `pkg`.
fn file_run(file: &[u8], speech: &[(u64, u64)], duration_ms: u64) -> FakeIo {
    let mut io = FakeIo::new(Signal::new(duration_ms, speech));
    io.pkg.insert(SHIPPED_PATH.into(), file.to_vec());
    let o = Options {
        corrector: START_CORRECTOR,
        ..opts()
    };
    run_with(
        &mut io,
        &mut Synthetic::default(),
        duration_ms,
        Some("en"),
        json!({}),
        o,
    )
    .unwrap();
    io
}

#[test]
fn shipped_start_model_runs_from_the_package() {
    // The synthetic aligner packs words back to back, so the limits hold every start the
    // shipped model would move earlier (`speech_models.rs` measures it on real speech); here it
    // must load, be named, leave the ends to the end rule and give the same bytes each run.
    let speech = [(1_000, 4_000), (6_000, 9_500)];
    let (raw, ..) = run(12_000, &speech, Some("en"));
    let io = file_run(SHIPPED, &speech, 12_000);
    let (a, b) = (transcript(&raw), transcript(&io));
    b.validate(12_000).unwrap();
    assert_eq!(
        (a.models.corrector.as_str(), b.models.corrector.as_str()),
        (NONE, CORRECTOR_NAME)
    );
    assert_eq!(a.words.len(), b.words.len());
    for (x, y) in a.words.iter().zip(&b.words) {
        assert_eq!((x.text.as_str(), x.end_ms), (y.text.as_str(), y.end_ms));
        assert!(y.start_ms < y.end_ms);
    }
    assert_eq!(
        file_run(SHIPPED, &speech, 12_000).outputs[OUTPUT],
        io.outputs[OUTPUT]
    );
}

#[test]
fn start_model_file_moves_starts() {
    // A model of +10 ms in the package's place: every start moves later by 10 ms (each
    // synthetic word is longer than MIN_WORD_MS + 10), the ends stay.
    let later = Model::new(Boundary::Start, 10.0, vec![vec![Node::leaf(0.0)]]).unwrap();
    let speech = [(1_000, 4_000), (6_000, 9_500)];
    let (raw, ..) = run(12_000, &speech, Some("en"));
    let io = file_run(&later.to_bytes(), &speech, 12_000);
    let (a, b) = (transcript(&raw), transcript(&io));
    assert_eq!(b.models.corrector, CORRECTOR_NAME);
    assert!(!a.words.is_empty());
    for (x, y) in a.words.iter().zip(&b.words) {
        assert_eq!(
            (y.start_ms, y.end_ms),
            (x.start_ms + 10, x.end_ms),
            "{x:?} -> {y:?}"
        );
    }
}

#[test]
fn start_corrector_missing_or_corrupt_refused() {
    let speech = [(1_000, 4_000)];
    let refused = |file: Option<Vec<u8>>| {
        let mut io = FakeIo::new(Signal::new(6_000, &speech));
        if let Some(bytes) = file {
            io.pkg.insert(SHIPPED_PATH.into(), bytes);
        }
        let o = Options {
            corrector: START_CORRECTOR,
            ..opts()
        };
        let err = run_with(
            &mut io,
            &mut Synthetic::default(),
            6_000,
            Some("en"),
            json!({}),
            o,
        )
        .unwrap_err();
        assert_eq!(err.code, "ANALYSIS_FAILED", "{err:?}");
        assert_eq!(
            (
                err.details["stage"].as_str(),
                err.details["reason"].as_str()
            ),
            (Some("boundary"), Some("corrector")),
            "{err:?}"
        );
        // Refused before any work: no input read, nothing written.
        assert!(io.ranges.is_empty() && io.outputs.is_empty());
    };
    refused(None);
    refused(Some(SHIPPED[..SHIPPED.len() - 1].to_vec()));
    let mut magic = SHIPPED.to_vec();
    magic[0] ^= 0xff;
    refused(Some(magic));
    let end = Model::new(Boundary::End, 0.0, vec![vec![Node::leaf(0.0)]]).unwrap();
    refused(Some(end.to_bytes()));
}

#[test]
fn end_rule_from_the_params() {
    let speech = [(1_000, 4_000), (6_000, 8_000)];
    let ends = |params: Value| -> Result<Vec<u64>, PluginError> {
        let mut io = FakeIo::new(Signal::new(10_000, &speech));
        run_with(
            &mut io,
            &mut Synthetic::default(),
            10_000,
            Some("en"),
            params,
            opts(),
        )?;
        Ok(transcript(&io).words.iter().map(|w| w.end_ms).collect())
    };
    let raw = ends(json!({})).unwrap();
    assert_eq!(ends(json!({ "endRules": { "en": "raw" } })).unwrap(), raw);
    // Another language's rule does not apply.
    assert_eq!(
        ends(json!({ "endRules": { "de": "raw+40" } })).unwrap(),
        raw
    );
    let later = ends(json!({ "endRules": { "en": "raw+40" } })).unwrap();
    assert_ne!(later, raw);
    assert!(later.iter().zip(&raw).all(|(l, r)| l >= r));
    // A corrector rule needs the end model, which the analyzer does not use (it is a Task 25
    // candidate only); anything else is refused.
    let err = ends(json!({ "endRules": { "en": "corrector" } })).unwrap_err();
    assert_eq!(err.details["reason"], "corrector");
    let err = ends(json!({ "endRules": { "en": "raw+15" } })).unwrap_err();
    assert_eq!(err.code, "INVALID_REQUEST");
    let err = ends(json!({ "endRule": "raw" })).unwrap_err();
    assert_eq!(err.code, "INVALID_REQUEST");
    // Keys are the six languages' tags exactly: one spelling per rule, so one recipe.
    for key in ["ja", "pt-BR", "EN"] {
        let err = ends(json!({ "endRules": { key: "raw" } })).unwrap_err();
        assert_eq!(
            (err.code.as_str(), err.details["reason"].as_str()),
            ("INVALID_REQUEST", Some("params")),
            "{key}"
        );
    }
}

#[test]
fn in_budget_refused_up_front() {
    // 33,235,432 ms (9 h 13 min 55 s) of input is the most that fits the 4 GiB of in/ a job
    // may copy: 2 × 33,235,432 + 19 pages × 32 s + 30 s = 2³² / 64 bytes a millisecond.
    let fits = 33_235_432;
    assert_eq!(pcm::worst_bytes(fits, pcm::PAGE_MS), pcm::IN_BYTES_CAP);
    pcm::check_budget(fits, pcm::PAGE_MS).unwrap();
    pcm::check_budget(fits + 1, pcm::PAGE_MS).unwrap_err();
    let over = 9 * 60 * MIN + 20 * MIN;
    let err = pcm::check_budget(over, pcm::PAGE_MS).unwrap_err();
    assert_eq!(
        (err.code.as_str(), err.details["limit"].as_str()),
        ("MEDIA_LIMIT", Some("inputBytes"))
    );
    let mut io = FakeIo::new(Signal::new(0, &[]));
    let mut e = Synthetic::default();
    let err = run_with(&mut io, &mut e, over, Some("en"), json!({}), opts()).unwrap_err();
    assert_eq!(err.code, "MEDIA_LIMIT");
    assert!(io.ranges.is_empty());
}

#[test]
fn a_bad_pcm_reply_fails_the_pcm_stage() {
    let mut io = FakeIo::new(Signal::new(5_000, &[(1_000, 3_000)]));
    io.tamper = Some(|r| r.start_sample += 16);
    let err = run_with(
        &mut io,
        &mut Synthetic::default(),
        5_000,
        Some("en"),
        json!({}),
        opts(),
    )
    .unwrap_err();
    assert_eq!(err.code, "ANALYSIS_FAILED");
    assert_eq!(
        (
            err.details["stage"].as_str(),
            err.details["reason"].as_str()
        ),
        (Some("pcm"), Some("reply"))
    );
    let mut io = FakeIo::new(Signal::new(5_000, &[(1_000, 3_000)]));
    io.tamper = Some(|r| r.frames += 1);
    let err = run_with(
        &mut io,
        &mut Synthetic::default(),
        5_000,
        Some("en"),
        json!({}),
        opts(),
    )
    .unwrap_err();
    assert_eq!(err.details["stage"], "pcm");
}

#[test]
fn another_analyzer_is_unknown() {
    let mut io = FakeIo::new(Signal::new(1_000, &[]));
    let mut j = job(1_000, Some("en"), json!({}));
    j.analyzer = "scenes".into();
    let err = speech::run(&mut io, &mut Synthetic::default(), &j, opts()).unwrap_err();
    // The SDK's contract for an analyzer the code lacks (Task 26).
    assert_eq!(err.code, "PLUGIN_PROTOCOL");
    assert_eq!(err.details["reason"], "unknownAnalyzer");
    assert_eq!(err.details["analyzer"], "scenes");
}

#[test]
fn input_shorter_than_its_duration() {
    // The feed ends 50 ms before the stated 6 s (its rounding): transcribed as far as it goes.
    let mut io = FakeIo::new(Signal::new(5_950, &[(1_000, 3_000)]));
    run_with(
        &mut io,
        &mut Synthetic::default(),
        6_000,
        Some("en"),
        json!({}),
        opts(),
    )
    .unwrap();
    let t = transcript(&io);
    t.validate(6_000).unwrap();
    assert!(!t.words.is_empty());
    assert!(t.words.iter().all(|w| w.end_ms <= 5_950));
    // The feed ending on a page's start, 50 ms short: the host refuses that last page as past
    // its end, which is the input's end, not a fault.
    let mut io = FakeIo::new(Signal::new(6_000, &[(1_000, 3_000)]));
    let pages = Options {
        page_ms: 3_000,
        ..opts()
    };
    run_with(
        &mut io,
        &mut Synthetic::default(),
        6_050,
        Some("en"),
        json!({}),
        pages,
    )
    .unwrap();
    assert_eq!(io.ranges[..3], [(0, 3_000), (3_000, 6_000), (6_000, 6_050)]);
    transcript(&io).validate(6_050).unwrap();
    // Two seconds short is a host's fault, not an input's end.
    let mut io = FakeIo::new(Signal::new(4_000, &[(1_000, 3_000)]));
    let err = run_with(
        &mut io,
        &mut Synthetic::default(),
        6_000,
        Some("en"),
        json!({}),
        opts(),
    )
    .unwrap_err();
    assert_eq!(
        (
            err.details["stage"].as_str(),
            err.details["reason"].as_str()
        ),
        (Some("pcm"), Some("short"))
    );
    // So is a short page in the middle.
    let mut io = FakeIo::new(Signal::new(3_000, &[(1_000, 2_500)]));
    let small = Options {
        page_ms: 2_000,
        ..opts()
    };
    let err = run_with(
        &mut io,
        &mut Synthetic::default(),
        6_000,
        Some("en"),
        json!({}),
        small,
    )
    .unwrap_err();
    assert_eq!(err.details["reason"], "short");
    assert!(io.outputs.is_empty());
}

#[test]
fn a_short_pass_2_page_fails_the_pcm_stage() {
    // Pass 1 (one page) is whole; every later copy comes up short.
    let mut io = FakeIo::new(Signal::new(10_000, &[(2_000, 6_000)]));
    io.short_from = Some(2);
    let err = run_with(
        &mut io,
        &mut Synthetic::default(),
        10_000,
        Some("en"),
        json!({}),
        opts(),
    )
    .unwrap_err();
    assert_eq!(err.code, "ANALYSIS_FAILED");
    assert_eq!(
        (
            err.details["stage"].as_str(),
            err.details["reason"].as_str()
        ),
        (Some("pcm"), Some("short"))
    );
    assert!(io.outputs.is_empty());
}

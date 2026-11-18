//! The worklet build's mixer (6F Task 7, Decision 14), natively: the A0 corpus through span
//! slots, the wants contract, cursors, underruns, seeks and the allocation-free quantum.
//!
//! Run with `cargo test -p fin-wasm --no-default-features --features worklet`.
#![cfg(feature = "worklet")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use fin_audio::channels::Canonical;
use fin_audio::testing::a0;
use fin_audio::testing::signals::{noise, pink, sine};
use fin_audio::testing::source::MemSource;
use fin_audio::{Limiter, Mixer, PcmSource, Stereo, Want, peaks, sample_at};
use fin_core::eval::AudioPlan;
use fin_core::{CoreError, Rational};
use fin_wasm::worklet::window::{SLOT_FRAMES, SLOTS};
use fin_wasm::worklet::{PRIME_STEP, QUANTUM, Rendered, Stats, Worklet, sounded_from};
use serde_json::{Value, json};

// ---- a counting allocator (armed per thread, so parallel tests do not count) ----

struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
}

fn count(bytes: usize) {
    let _ = ARMED.try_with(|a| {
        if a.get() {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
            let _ = BYTES.try_with(|c| c.set(c.get() + bytes as u64));
        }
    });
}

// SAFETY: every call forwards to `System` unchanged; the counters are thread-local `Cell`s with
// const initialisers, which never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// `f`'s allocations on this thread: (count, bytes).
fn counted<T>(f: impl FnOnce() -> T) -> (T, u64, u64) {
    ALLOCS.with(|c| c.set(0));
    BYTES.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    let v = f();
    ARMED.with(|a| a.set(false));
    (v, ALLOCS.with(Cell::get), BYTES.with(Cell::get))
}

// ---- plans and sources ----

fn a0_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fin-audio/tests/a0")
}

fn read_json(path: PathBuf) -> Value {
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

/// Every A0 corpus file, sorted by name.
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
                read_json(dir.join(&n)),
            )
        })
        .collect()
}

fn corpus_file(name: &str) -> Value {
    read_json(a0_dir().join("plans").join(format!("{name}.json")))
}

/// A gain and pan of 0 dB / centre over `[from, to)`; optionally the 05-chain item's four
/// effects (eq, compressor, gate, de-esser) with their first segment's values over the span.
fn item(
    id: &str,
    asset: &str,
    span: (&str, &str),
    source_from: &str,
    speed: &str,
    fx: bool,
) -> Value {
    let (from, to) = span;
    let seg = |k: &str| json!({"from": from, "to": to, k: [0.0, 0.0], "interp": {"type": "hold"}, "u": [0.0, 1.0]});
    let mut v = json!({"item": id, "track": "t1", "asset": asset, "from": from, "to": to,
        "sourceFrom": source_from, "speed": speed, "gain": [seg("db")], "pan": [seg("pan")]});
    if fx {
        let mut effects = corpus_file("05-chain")["plan"]["items"][0]["effects"].clone();
        for e in effects.as_array_mut().unwrap() {
            if let Some(nums) = e.get_mut("numbers").and_then(Value::as_object_mut) {
                for segs in nums.values_mut() {
                    let mut s = segs[0].clone();
                    s["from"] = json!(from);
                    s["to"] = json!(to);
                    *segs = json!([s]);
                }
            }
        }
        v["effects"] = effects;
    }
    v
}

fn plan(from: &str, to: &str, items: Vec<Value>) -> AudioPlan {
    serde_json::from_value(json!({"timeline": "tl1", "from": from, "to": to, "items": items}))
        .unwrap()
}

fn stereo_signal(secs: f64, seed: u64) -> Canonical {
    let (a, b) = (
        pink(seed, secs, 48_000),
        sine(220.0 + seed as f64, -12.0, secs, 48_000),
    );
    let n = noise(seed + 100, secs, 48_000);
    Canonical::Stereo(Stereo {
        l: a.iter().zip(&b).map(|(x, y)| 0.5 * x + y).collect(),
        r: a.iter().zip(&n).map(|(x, y)| 0.5 * x + 0.1 * y).collect(),
    })
}

fn mono_signal(secs: f64, seed: u64) -> Canonical {
    let (a, b) = (pink(seed, secs, 48_000), sine(330.0, -9.0, secs, 48_000));
    Canonical::Mono(a.iter().zip(&b).map(|(x, y)| 0.5 * x + y).collect())
}

fn layout_of(c: &Canonical) -> fin_audio::SourceLayout {
    match c {
        Canonical::Mono(_) => fin_audio::SourceLayout::Mono,
        Canonical::Stereo(_) => fin_audio::SourceLayout::Stereo,
    }
}

/// A worklet over `plan` with `sources` registered in their (sorted) order; source id `i` is
/// the `i`-th asset.
fn worklet(plan: &AudioPlan, sources: &BTreeMap<String, Canonical>) -> Worklet {
    let mut w = Worklet::new(&serde_json::to_vec(plan).unwrap()).unwrap();
    for (i, (asset, c)) in sources.iter().enumerate() {
        assert_eq!(w.source(asset, layout_of(c)).unwrap(), i);
    }
    w
}

/// Copies source frames `[at, at + dst.len())` of `ch` into `dst`, zeros outside the source.
fn copy_at(ch: &[f32], at: i64, dst: &mut [f32]) {
    fin_audio::testing::source::copy_at(ch, at, dst);
}

/// What JS does before a quantum: every want's frames into its cursor's slot. `skip` leaves a
/// want unfilled; `shift` fills it from another offset.
fn fill_one(w: &mut Worklet, src: &Canonical, want: &Want, shift: i64) -> bool {
    let Some(mut region) = w.window(want.source, want.cursor, want.at + shift, want.frames) else {
        return false;
    };
    let n = want.frames;
    match src {
        Canonical::Mono(m) => copy_at(m, want.at + shift, &mut region[..n]),
        Canonical::Stereo(s) => {
            let (l, r) = region.split_at_mut(n);
            copy_at(&s.l, want.at + shift, l);
            copy_at(&s.r, want.at + shift, r);
        }
    }
    true
}

/// Drives `w` for `frames` output frames (priming renders give none), filling every window.
fn play(w: &mut Worklet, srcs: &[&Canonical], frames: usize) -> Stereo {
    play_with(w, srcs, frames, |_, _| 0)
}

/// As [`play`], with `shift(quantum, want)` the offset each window is filled from (`i64::MAX`:
/// left unfilled).
fn play_with(
    w: &mut Worklet,
    srcs: &[&Canonical],
    frames: usize,
    mut shift: impl FnMut(usize, &Want) -> i64,
) -> Stereo {
    let mut out = Stereo::default();
    let (mut l, mut r) = ([0f32; QUANTUM], [0f32; QUANTUM]);
    let mut wants = Vec::new();
    let mut q = 0;
    while out.len() < frames {
        wants.clear();
        wants.extend_from_slice(w.wants());
        for want in &wants {
            let s = shift(q, want);
            if s != i64::MAX {
                fill_one(w, srcs[want.source], want, s);
            }
        }
        let n = QUANTUM.min(frames - out.len());
        if w.render(&mut l[..n], &mut r[..n]).unwrap() == Rendered::Mixed {
            out.l.extend_from_slice(&l[..n]);
            out.r.extend_from_slice(&r[..n]);
            q += 1;
        }
    }
    out
}

/// The native mixer over in-memory sources from `plan.from`, in blocks of `block`.
fn native(
    plan: &AudioPlan,
    sources: &BTreeMap<String, Canonical>,
    frames: usize,
    block: usize,
) -> Stereo {
    let map = sources
        .iter()
        .map(|(a, c)| (a.clone(), MemSource::boxed(c.clone())))
        .collect();
    let mut m = Mixer::new(plan, map).unwrap();
    let mut out = Stereo::default();
    let mut b = Stereo::default();
    while out.len() < frames {
        b.l.resize(block.min(frames - out.len()), 0.0);
        m.render(&mut b).unwrap();
        out.l.extend_from_slice(&b.l);
        out.r.extend_from_slice(&b.r);
    }
    out
}

fn assert_bits_eq(what: &str, want: &Stereo, got: &Stereo) {
    assert_eq!(want.len(), got.len(), "{what}: lengths");
    for (c, (a, b)) in [("L", (&want.l, &got.l)), ("R", (&want.r, &got.r))] {
        if let Some(i) = a
            .iter()
            .zip(b.iter())
            .position(|(x, y)| x.to_bits() != y.to_bits())
        {
            panic!(
                "{what}: first difference at frame {i} ({c}): native {:e}, worklet {:e}",
                a[i], b[i]
            );
        }
    }
}

fn hash_interleaved(s: &Stereo) -> String {
    let bytes: Vec<u8> =
        s.l.iter()
            .zip(&s.r)
            .flat_map(|(l, r)| [l.to_le_bytes(), r.to_le_bytes()])
            .flatten()
            .collect();
    blake3::hash(&bytes).to_hex().to_string()
}

fn non_silent(s: &Stereo) -> bool {
    s.l.iter().chain(&s.r).any(|&v| v != 0.0)
}

// ---- the tests ----

/// The 12 A0 plans (`12-pre-roll`'s pre-rolls primed), fed only through wants → window copies in 128-frame quanta, give the
/// committed A0 hashes (and peaks), with no underrun.
#[test]
fn a0_corpus_equal_through_windows() {
    let expected = read_json(a0_dir().join("expected.json"));
    let cases = corpus();
    assert_eq!(cases.len(), 12, "the A0 corpus has 12 plans");
    for (name, file) in cases {
        let plan: AudioPlan = serde_json::from_value(file["plan"].clone()).unwrap();
        let srcs = a0::sources(&file["sources"], 1_000);
        let total = (sample_at(plan.to).unwrap() - sample_at(plan.from).unwrap()) as usize;
        let mut w = worklet(&plan, &srcs);
        let list: Vec<&Canonical> = srcs.values().collect();
        let mut out = play(&mut w, &list, total);
        let stats = w.stats();
        assert_eq!(stats.underrun_frames, 0, "{name}: underruns {stats:?}");
        assert_eq!(stats.refused_windows, 0, "{name}: refused windows");
        if let Some(db) = file["master"]["limiterDbtp"].as_f64() {
            let mut lim = Limiter::new(db);
            let mut done = Stereo::default();
            for i in (0..total).step_by(QUANTUM) {
                let j = (i + QUANTUM).min(total);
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
        let want = &expected["plans"][&name];
        assert_eq!(
            want["blake3"].as_str(),
            Some(hash_interleaved(&out).as_str()),
            "{name}: A0 hash"
        );
        if file["master"]["peaks"].as_bool() == Some(true) {
            let p = blake3::hash(&peaks(&out).to_bytes()).to_hex().to_string();
            assert_eq!(want["peaks"].as_str(), Some(p.as_str()), "{name}: A0 peaks");
        }
    }
}

/// A source that records every read the mixer makes (source index, at, frames).
struct Recording {
    inner: MemSource,
    index: usize,
    log: Rc<RefCell<Vec<(usize, i64, usize)>>>,
}

impl PcmSource for Recording {
    fn layout(&self) -> fin_audio::SourceLayout {
        self.inner.layout()
    }
    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        self.log.borrow_mut().push((self.index, at, frames));
        self.inner.read(at, frames, out)
    }
}

/// Drives a native mixer as the worklet does (prime while primes are wanted, else render) and
/// checks that its reads are exactly the wants: every read was asked for, every non-empty want
/// was read, and no two wants of one quantum share a cursor.
fn check_wants(what: &str, plan: &AudioPlan, sources: &BTreeMap<String, Canonical>, frames: usize) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let map = sources
        .iter()
        .enumerate()
        .map(|(i, (a, c))| {
            let s: Box<dyn PcmSource> = Box::new(Recording {
                inner: MemSource::new(c.clone()),
                index: i,
                log: Rc::clone(&log),
            });
            (a.clone(), s)
        })
        .collect();
    let mut m = Mixer::new(plan, map).unwrap();
    m.prepare(QUANTUM, PRIME_STEP);
    let mut buf = vec![Want::default(); plan.items.len()];
    let (mut done, mut b, mut reads, mut primes) = (0, Stereo::default(), 0, 0);
    while done < frames {
        let n = QUANTUM.min(frames - done);
        log.borrow_mut().clear();
        let k = m.prime_wants_into(QUANTUM, PRIME_STEP, &mut buf);
        let priming = k > 0;
        let k = if priming {
            k
        } else {
            m.wants_into(n, &mut buf)
        };
        assert!(k <= buf.len(), "{what}: more wants than items");
        let wants = &buf[..k];
        for (i, a) in wants.iter().enumerate() {
            assert!(
                a.frames <= SLOT_FRAMES,
                "{what}: a want larger than a slot: {a:?}"
            );
            for c in &wants[i + 1..] {
                assert!(
                    (a.source, a.cursor) != (c.source, c.cursor),
                    "{what} at {done}: two wants on one cursor: {a:?} {c:?}"
                );
            }
        }
        if priming {
            m.prime(QUANTUM, PRIME_STEP).unwrap();
            primes += 1;
        } else {
            b.l.resize(n, 0.0);
            m.render(&mut b).unwrap();
            done += n;
        }
        let mut got: Vec<(usize, i64, usize)> =
            log.borrow().iter().copied().filter(|r| r.2 > 0).collect();
        let mut asked: Vec<(usize, i64, usize)> = wants
            .iter()
            .filter(|w| w.frames > 0)
            .map(|w| (w.source, w.at, w.frames))
            .collect();
        got.sort_unstable();
        asked.sort_unstable();
        assert_eq!(
            got, asked,
            "{what}: the reads at sample {done} (priming: {priming}) are not the wants"
        );
        reads += got.len();
    }
    assert!(reads > 0, "{what}: nothing was read");
    eprintln!("{what}: {reads} reads, {primes} priming steps");
}

/// A mixer reading outside what it asked for fails: speeds 0.5–2, crossfades, mono and stereo,
/// from the plan's start and from inside stretched items (priming).
#[test]
fn wants_cover_every_read() {
    for name in ["06-fades-crossfades", "08-speeds", "05-chain"] {
        let file = corpus_file(name);
        let plan: AudioPlan = serde_json::from_value(file["plan"].clone()).unwrap();
        let srcs = a0::sources(&file["sources"], 1_000);
        let total = (sample_at(plan.to).unwrap() - sample_at(plan.from).unwrap()) as usize;
        check_wants(name, &plan, &srcs, total);
    }
    let srcs: BTreeMap<String, Canonical> = [
        ("m".to_string(), mono_signal(14.0, 3)),
        ("s".to_string(), stereo_signal(14.0, 4)),
    ]
    .into();
    let items = vec![
        item("i1", "s", ("0", "3"), "0", "1/2", false),
        item("i2", "s", ("2", "5"), "1", "2/3", true),
        item("i3", "m", ("5/2", "6"), "0", "1", false),
        item("i4", "m", ("4", "7"), "2", "1001/1000", false),
        item("i5", "s", ("9/2", "8"), "3", "3/2", false),
        item("i6", "m", ("6", "9"), "1/3", "2", true),
        item("i7", "s", ("7", "9"), "5", "1", false),
    ];
    let p = plan("0", "9", items.clone());
    check_wants("speeds", &p, &srcs, 9 * 48_000);
    // From inside stretched items: their catch-up is primed in reads of at most a slot.
    let p = plan("13/2", "9", items);
    check_wants("speeds from 6.5 s", &p, &srcs, (5 * 48_000) / 2);
}

/// Two items of one asset at source 0 s and 60 s, overlapping on the timeline (and a stretched
/// pair), read through two cursors: A0-equal to the native mix.
#[test]
fn overlapping_uses_far_apart_offsets() {
    let srcs: BTreeMap<String, Canonical> = [("a".to_string(), stereo_signal(70.0, 7))].into();
    let p = plan(
        "0",
        "5",
        vec![
            item("near", "a", ("0", "3"), "0", "1", false),
            item("far", "a", ("1", "4"), "60", "1", true),
            item("mid", "a", ("1/2", "5"), "30", "3/2", false),
            item("late", "a", ("2", "5"), "45", "1/2", false),
        ],
    );
    let total = 5 * 48_000;
    let mut w = worklet(&p, &srcs);
    let list: Vec<&Canonical> = srcs.values().collect();
    let mut got = play(&mut w, &list, 60_000);
    // At 1.25 s: "near" at source 1.25 s, "mid" (stretched) and "far" at 60.25 s, one cursor
    // each.
    let wants = w.wants().to_vec();
    let mut cursors: Vec<usize> = wants.iter().map(|x| x.cursor).collect();
    cursors.sort_unstable();
    assert_eq!(cursors, [0, 1, 2], "{wants:?}");
    assert_eq!(
        (wants[0].at, wants[1].at),
        (60_000, 60 * 48_000 + 12_000),
        "{wants:?}"
    );
    let rest = play(&mut w, &list, total - 60_000);
    got.l.extend_from_slice(&rest.l);
    got.r.extend_from_slice(&rest.r);
    assert_eq!(w.stats().underrun_frames, 0);
    let want = native(&p, &srcs, total, QUANTUM);
    assert!(non_silent(&want));
    assert_bits_eq("far apart offsets", &want, &got);
}

/// A 17th concurrent cursor on one asset gets no slot: that item reads zeros and is reported;
/// the other sixteen play exactly.
#[test]
fn seventeenth_cursor_stalls_that_item() {
    let srcs: BTreeMap<String, Canonical> = [("a".to_string(), mono_signal(36.0, 5))].into();
    let items: Vec<Value> = (0..17)
        .map(|i| {
            item(
                &format!("i{i}"),
                "a",
                ("0", "1"),
                &(2 * i).to_string(),
                "1",
                false,
            )
        })
        .collect();
    let p = plan("0", "1", items.clone());
    let mut w = worklet(&p, &srcs);
    let wants = w.wants().to_vec();
    assert_eq!(wants.len(), 17);
    let late = wants
        .iter()
        .find(|x| x.cursor >= SLOTS)
        .expect("a 17th cursor");
    assert_eq!(
        late.item, 16,
        "the 17th item (in plan order) is the one past the slots"
    );
    assert!(
        w.window(late.source, late.cursor, late.at, late.frames)
            .is_none(),
        "no 17th slot"
    );
    let list: Vec<&Canonical> = srcs.values().collect();
    let got = play(&mut w, &list, 48_000);
    let s = w.stats();
    assert!(s.cursor_stalls > 0 && s.stalled_item == Some(16), "{s:?}");
    assert_eq!(
        s.underrun_frames, 48_000,
        "the stalled item's every frame is counted"
    );
    let want = native(
        &plan("0", "1", items[..16].to_vec()),
        &srcs,
        48_000,
        QUANTUM,
    );
    assert_bits_eq("sixteen cursors", &want, &got);
}

/// Frames no slot holds are zeros, counted, and nothing else changes.
#[test]
fn window_outside_is_zero_and_counted() {
    let srcs: BTreeMap<String, Canonical> = [("a".to_string(), stereo_signal(2.0, 9))].into();
    let p = plan("0", "1", vec![item("i", "a", ("0", "1"), "0", "1", false)]);
    let mut w = worklet(&p, &srcs);
    let list: Vec<&Canonical> = srcs.values().collect();
    // Quanta 100..110 left unfilled; quantum 200 filled 64 frames late.
    let got = play_with(&mut w, &list, 48_000, |q, _| match q {
        100..110 => i64::MAX,
        200 => 64,
        _ => 0,
    });
    let s = w.stats();
    assert_eq!(s.underrun_frames, 10 * 128 + 64, "{s:?}");
    assert_eq!(s.underrun_reads, 11);
    let mut want = native(&p, &srcs, 48_000, QUANTUM);
    let Canonical::Stereo(src) = &srcs["a"] else {
        unreachable!()
    };
    want.l[100 * 128..110 * 128].fill(0.0);
    want.r[100 * 128..110 * 128].fill(0.0);
    // The late window holds source frames [at + 64, at + 192): the read's first 64 frames are
    // missing, and its last 64 come from the window (the same source frames).
    want.l[200 * 128..200 * 128 + 64].fill(0.0);
    want.r[200 * 128..200 * 128 + 64].fill(0.0);
    assert_eq!(want.l[200 * 128 + 64], src.l[200 * 128 + 64]);
    assert_bits_eq("outside the windows", &want, &got);
}

fn seek_plan() -> (AudioPlan, BTreeMap<String, Canonical>) {
    let srcs: BTreeMap<String, Canonical> = [
        ("m".to_string(), mono_signal(16.0, 11)),
        ("s".to_string(), stereo_signal(16.0, 12)),
    ]
    .into();
    let p = plan(
        "0",
        "8",
        vec![
            item("a", "s", ("0", "6"), "0", "3/2", true),
            item("b", "s", ("1", "5"), "2", "1", true),
            item("c", "m", ("2", "8"), "1", "1/2", false),
            item("d", "m", ("3", "7"), "0", "2", true),
        ],
    );
    (p, srcs)
}

/// A seek to sample `s` equals the mix of the range from `s` (Batch X, D6: each item `s` clips
/// sounded from there with the pre-roll `PreRoll::at_seek` gives it, primed), forwards and
/// back, and each clipped item primes about 500 ms of pre-roll, not everything from its
/// origin.
#[test]
fn seek_restarts_items_exactly() {
    let (p, srcs) = seek_plan();
    let list: Vec<&Canonical> = srcs.values().collect();
    let mut w = worklet(&p, &srcs);
    play(&mut w, &list, 24_000);
    for s in [153_611i64, 4_801, 288_000] {
        w.seek(s).unwrap();
        let before = w.stats().priming;
        let frames = (sample_at(p.to).unwrap() - s).min(96_000) as usize;
        let got = play(&mut w, &list, frames);
        let fresh = sounded_from(&p, s).unwrap();
        let want = native(&fresh, &srcs, frames, 1_000);
        assert!(non_silent(&want));
        assert_bits_eq(&format!("seek to {s}"), &want, &got);
        let primed = w.stats().priming - before;
        eprintln!("seek to {s}: {primed} priming renders");
        if s == 153_611 {
            assert!(primed > 0, "a seek into stretched items primes them");
            let clipped = sounded_from(&p, s).unwrap();
            assert!(
                clipped
                    .items
                    .iter()
                    .filter(|it| it.pre_roll.is_some())
                    .count()
                    >= 3
            );
            // Four pre-rolls of at most 24,512 frames (their input at most twice that, at 2×)
            // in budgets of PRIME_STEP: never the seconds of catch-up a run from the origin is.
            assert!(
                primed < (4 * 2 * 24_512 / PRIME_STEP) as u64,
                "{primed} priming renders"
            );
        }
        assert_eq!(w.stats().underrun_frames, 0);
    }
}

/// The 10 s plan of the allocation and cost tests: stretched items (0.5–2, mono and stereo),
/// all four effects, items starting and ending inside the run.
fn busy_plan() -> (AudioPlan, BTreeMap<String, Canonical>) {
    let srcs: BTreeMap<String, Canonical> = [
        ("m".to_string(), mono_signal(22.0, 21)),
        ("s".to_string(), stereo_signal(22.0, 22)),
    ]
    .into();
    let p = plan(
        "0",
        "10",
        vec![
            item("i1", "s", ("0", "4"), "0", "1", true),
            item("i2", "s", ("1", "5"), "1", "3/2", true),
            item("i3", "m", ("5/2", "7"), "0", "1/2", true),
            item("i4", "s", ("5", "10"), "2", "2", true),
            item("i5", "m", ("6", "19/2"), "3", "1001/1000", true),
            item("i6", "m", ("3", "10"), "4", "1", true),
            item("i7", "s", ("7", "10"), "6", "2/3", false),
            item("i8", "s", ("15/2", "10"), "10", "1", true),
        ],
    );
    (p, srcs)
}

/// No allocation inside wants, windows and renders once the sources are registered: stretched
/// items, all four effects, 10 s of quanta (and a seek's priming after).
#[test]
fn render_never_allocates() {
    let (p, srcs) = busy_plan();
    let list: Vec<&Canonical> = srcs.values().collect();
    let mut w = worklet(&p, &srcs);
    let mut wants: Vec<Want> = Vec::with_capacity(p.items.len());
    let (mut l, mut r) = ([0f32; QUANTUM], [0f32; QUANTUM]);
    let mut run = |w: &mut Worklet, quanta: usize| -> (u64, u64, bool) {
        let mut sound = false;
        let ((), n, bytes) = counted(|| {
            let mut q = 0;
            while q < quanta {
                wants.clear();
                wants.extend_from_slice(w.wants());
                for want in &wants {
                    assert!(fill_one(w, list[want.source], want, 0));
                }
                if w.render(&mut l, &mut r).unwrap() == Rendered::Mixed {
                    sound |= l.iter().chain(&r).any(|&v| v != 0.0);
                    q += 1;
                }
            }
        });
        (n, bytes, sound)
    };
    let (n, bytes, sound) = run(&mut w, 10 * 48_000 / QUANTUM);
    assert!(sound, "the run is not silent");
    assert_eq!((n, bytes), (0, 0), "allocations in 10 s of quanta");
    assert_eq!(w.stats().underrun_frames, 0);
    // After a seek (which may allocate), priming and playing allocate nothing either: the
    // seek clips stretched items (their stretchers built from a later grain region, lent from
    // the pool) and effect items, whose pre-rolls prime through lent and reserved buffers.
    let clipped = sounded_from(&p, 3 * 48_000 + 77).unwrap();
    let pre = |stretched: bool| {
        clipped.items.iter().any(|it| {
            (it.speed != Rational::from_int(1)) == stretched
                && it.pre_roll.as_ref().is_some_and(|pr| pr.from > pr.origin)
        })
    };
    assert!(pre(true) && pre(false), "the seek clips both kinds");
    w.seek(3 * 48_000 + 77).unwrap();
    let (n, bytes, _) = run(&mut w, 2 * 48_000 / QUANTUM);
    assert!(w.stats().priming > 0);
    assert_eq!((n, bytes), (0, 0), "allocations while priming after a seek");
}

/// A plan change (new mixer and sources) may allocate: its cost is measured and printed.
#[test]
fn plan_swap_cost_recorded() {
    let (p, srcs) = busy_plan();
    let json = serde_json::to_vec(&p).unwrap();
    let start = std::time::Instant::now();
    let (w, n, bytes) = counted(|| {
        let mut w = Worklet::new(&json).unwrap();
        for (asset, c) in &srcs {
            w.source(asset, layout_of(c)).unwrap();
        }
        w
    });
    let took = start.elapsed();
    let mut w = w;
    let t = std::time::Instant::now();
    let ((), sn, sbytes) = counted(|| w.seek(4 * 48_000).unwrap());
    let seek = t.elapsed();
    eprintln!(
        "plan_swap_cost_recorded (native, debug={}): {} items, {} sources: new + sources {:.0} µs, {n} allocations, {bytes} B; seek {:.0} µs, {sn} allocations, {sbytes} B",
        cfg!(debug_assertions),
        p.items.len(),
        srcs.len(),
        took.as_secs_f64() * 1e6,
        seek.as_secs_f64() * 1e6
    );
    // Per stretched item (review S1): the whole plan change, and what `prepare` adds for each
    // stretched item still to come.
    let stretched = p
        .items
        .iter()
        .filter(|i| i.speed != Rational::from_int(1))
        .count();
    let (few, many) = (prepare_bytes(4), prepare_bytes(40));
    eprintln!(
        "plan_swap_cost_recorded: {stretched} stretched items: {} B per stretched item over the plan change; prepare: {few} B (1 sounding + 4 future stretched), {many} B (1 + 40): {} B per future stretched item",
        bytes / stretched as u64,
        (many - few) / 36
    );
    assert!(n > 0, "a plan change builds a mixer");
    let s: Stats = w.stats();
    assert_eq!((s.missing, s.skipped_effects), (0, 0));
}

// ---- the Task 7 review fixes ----

fn mem_sources(srcs: &BTreeMap<String, Canonical>) -> BTreeMap<String, Box<dyn PcmSource>> {
    srcs.iter()
        .map(|(a, c)| (a.clone(), MemSource::boxed(c.clone())))
        .collect()
}

/// The bytes `Mixer::prepare` allocates for a plan from 1 s: one stretched item sounding there
/// (entered mid-way) and `future` stretched quarter-second items after it, one after another,
/// alternating stereo and mono.
fn prepare_bytes(future: usize) -> u64 {
    let srcs: BTreeMap<String, Canonical> = [
        ("m".to_string(), mono_signal(3.0, 32)),
        ("s".to_string(), stereo_signal(3.0, 31)),
    ]
    .into();
    let mut items = vec![item("now", "s", ("0", "2"), "0", "3/2", false)];
    for i in 0..future {
        let (from, to) = (format!("{}/4", 8 + i), format!("{}/4", 9 + i));
        let asset = if i % 2 == 0 { "s" } else { "m" };
        let speed = if i % 3 == 0 { "2" } else { "2/3" };
        items.push(item(
            &format!("f{i}"),
            asset,
            (&from, &to),
            "0",
            speed,
            false,
        ));
    }
    let end = format!("{}/4", 9 + future);
    let p = plan("1", &end, items);
    let mut m = Mixer::new(&p, mem_sources(&srcs)).unwrap();
    let ((), _, bytes) = counted(|| m.prepare(QUANTUM, PRIME_STEP));
    bytes
}

/// Review S1: `prepare` reserves the stretch buffers by how many stretched items can sound at
/// once, not by how many are still to come: a future stretched item adds at most its quantum's
/// read buffer (1 KiB stereo), not a catch-up's worth.
#[test]
fn prepare_reserves_by_concurrency_not_count() {
    let (few, many) = (prepare_bytes(4), prepare_bytes(40));
    let per = (many.saturating_sub(few)) / 36;
    eprintln!(
        "prepare: {few} B with 4 future stretched items, {many} B with 40: {per} B per future stretched item"
    );
    assert!(
        per <= 2_048,
        "each future stretched item reserves {per} B ({few} B → {many} B)"
    );
}

/// Every want of the next quantum into its slot.
fn fill_all(w: &mut Worklet, srcs: &[&Canonical]) -> Vec<Want> {
    let wants = w.wants().to_vec();
    for want in &wants {
        fill_one(w, srcs[want.source], want, 0);
    }
    wants
}

/// Review S4: after a seek into stretched items no render reads more than a few quanta's worth
/// of source: a catch-up of any length is primed in steps of at most 1024 frames per render
/// (over every item: within the quantum budget), and the first audible quantum reads at most
/// 8192 per item. The stats say which quanta primed. The work from the seek to the first audible
/// quantum (priming renders and the source frames they push through WSOLA) is recorded.
#[test]
fn seek_to_first_audio_is_bounded() {
    let (p, srcs) = seek_plan();
    let list: Vec<&Canonical> = srcs.values().collect();
    let mut w = worklet(&p, &srcs);
    let (mut l, mut r) = ([0f32; QUANTUM], [0f32; QUANTUM]);
    for s in [24_000i64, 3 * 48_000 + 12_000, 5 * 48_000, 7 * 48_000] {
        w.seek(s).unwrap();
        let (mut primes, mut pushed) = (0usize, 0usize);
        let t = std::time::Instant::now();
        let first = loop {
            let wants = fill_all(&mut w, &list);
            let biggest = wants.iter().map(|x| x.frames).max().unwrap_or(0);
            let read: usize = wants.iter().map(|x| x.frames).sum();
            match w.render(&mut l, &mut r).unwrap() {
                Rendered::Priming => {
                    assert!(
                        read <= 1_024,
                        "seek to {s}: a priming render reads {read} frames"
                    );
                    assert!(w.stats().last_primed, "the stats say the quantum primed");
                    primes += 1;
                    pushed += read;
                }
                Rendered::Mixed => {
                    assert!(!w.stats().last_primed, "the stats say the quantum mixed");
                    assert!(
                        biggest <= 8_192,
                        "seek to {s}: the first audible quantum reads {biggest} frames of one item"
                    );
                    break read;
                }
            }
        };
        eprintln!(
            "seek_to_first_audio_recorded (native, debug={}): seek to {s}: {primes} priming renders pushing {pushed} source frames, then a first quantum reading {first}; {:.0} µs",
            cfg!(debug_assertions),
            t.elapsed().as_secs_f64() * 1e6
        );
    }
}

/// Review O4: a render shorter than a quantum decides priming as the wants did (for a whole
/// quantum), so it never reads what no window holds. Since Batch X a seek primes pre-rolls,
/// which any render length primes alike; the catch-up of an item entered mid-way, whose bound
/// does depend on the length, is the mixer's alone (a seek never enters an item mid-way), so
/// the edge where a quantum's catch-up primes and a 1-frame one would not is checked there,
/// and 1-frame renders after a seek to it are the native mix of the range in 1-frame blocks.
#[test]
fn short_render_agrees_with_wants() {
    let srcs: BTreeMap<String, Canonical> = [("s".to_string(), stereo_signal(8.0, 41))].into();
    let items = vec![
        item("st", "s", ("0", "4"), "0", "3/2", false),
        item("flat", "s", ("0", "4"), "1", "1", false),
    ];
    let edge = (1..=200i64)
        .map(|j| 512 * j - 64)
        .find(|&at| {
            let p = plan(&format!("{at}/48000"), "4", items.clone());
            let m = Mixer::new(&p, mem_sources(&srcs)).unwrap();
            m.prime_wants_into(QUANTUM, PRIME_STEP, &mut []) > 0
                && m.prime_wants_into(1, PRIME_STEP, &mut []) == 0
        })
        .expect("a start where a quantum primes and one frame does not");
    let p = plan("0", "4", items.clone());
    let list: Vec<&Canonical> = srcs.values().collect();
    let mut w = worklet(&p, &srcs);
    w.seek(edge).unwrap();
    let mut got = Stereo::default();
    let (mut l, mut r) = ([0f32; 1], [0f32; 1]);
    while got.len() < 600 {
        fill_all(&mut w, &list);
        if w.render(&mut l, &mut r).unwrap() == Rendered::Mixed {
            got.l.push(l[0]);
            got.r.push(r[0]);
        }
    }
    assert_eq!(w.stats().underrun_frames, 0, "at {edge}: {:?}", w.stats());
    let fresh = sounded_from(&p, edge).unwrap();
    let want = native(&fresh, &srcs, 600, 1);
    assert!(non_silent(&want));
    assert_bits_eq(&format!("1-frame renders from {edge}"), &want, &got);
}

/// Review O5: a render that fails drops the mixer (its items were partly advanced): every
/// later render answers the same error and nothing is wanted, until a seek starts a fresh one.
#[test]
fn render_error_drops_the_mixer() {
    let srcs: BTreeMap<String, Canonical> = [("s".to_string(), stereo_signal(3.0, 51))].into();
    // "far" starts at 0.5 s reading past the last source frame an i64 holds.
    let huge = format!("{}/48000", i64::MAX - 10);
    let p = plan(
        "0",
        "2",
        vec![
            item("st", "s", ("0", "2"), "0", "3/2", true),
            item("far", "s", ("1/2", "2"), &huge, "1", false),
        ],
    );
    let list: Vec<&Canonical> = srcs.values().collect();
    let mut w = worklet(&p, &srcs);
    play(&mut w, &list, 24_000);
    let (mut l, mut r) = ([0f32; QUANTUM], [0f32; QUANTUM]);
    fill_all(&mut w, &list);
    let e = w.render(&mut l, &mut r).unwrap_err();
    assert_eq!(e.code, "TIME_OVERFLOW", "{e:?}");
    assert!(w.wants().is_empty(), "a failed mixer wants nothing");
    assert_eq!(
        w.render(&mut l, &mut r).unwrap_err(),
        e,
        "the same error again"
    );
    assert_eq!(w.stats().position, 24_000);
    // Registering a source again builds a fresh mixer too (the module docs).
    assert_eq!(w.source("s", fin_audio::SourceLayout::Stereo).unwrap(), 0);
    assert!(!w.wants().is_empty(), "a fresh mixer after the source");
    w.seek(12_000).unwrap();
    let got = play(&mut w, &list, 12_000);
    let fresh = sounded_from(&p, 12_000).unwrap();
    assert_bits_eq(
        "after the seek",
        &native(&fresh, &srcs, 12_000, QUANTUM),
        &got,
    );
}

/// RENDER-2 through the worklet: NaN and ±inf source samples are silence, including those a
/// seek's priming reads (the pre-roll of the stretched item it clips), and they are counted
/// exactly as the export of the range from there counts them (the played ones: a pre-roll's
/// are not played, so not counted, Batch X).
#[test]
fn non_finite_counted_through_priming() {
    let mut src = stereo_signal(8.0, 61);
    let Canonical::Stereo(s) = &mut src else {
        unreachable!()
    };
    // Before the pre-roll, inside it (source about 2.25–3 s) and after the seek point.
    let at = [
        4_800usize, 30_001, 77_777, 120_000, 139_000, 150_000, 170_000, 200_000,
    ];
    for (i, at) in at.iter().enumerate() {
        let v = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY][i % 3];
        s.l[*at] = v;
        if i % 2 == 0 {
            s.r[*at + 1] = v;
        }
    }
    let srcs: BTreeMap<String, Canonical> = [("s".to_string(), src)].into();
    let p = plan(
        "0",
        "4",
        vec![item("st", "s", ("0", "4"), "0", "3/2", true)],
    );
    let list: Vec<&Canonical> = srcs.values().collect();
    let mut w = worklet(&p, &srcs);
    let at = 2 * 48_000 + 77;
    w.seek(at).unwrap();
    let frames = 48_000;
    let got = play(&mut w, &list, frames);
    assert!(w.stats().priming > 0, "the seek primes");
    let fresh = sounded_from(&p, at).unwrap();
    let mut m = Mixer::new(&fresh, mem_sources(&srcs)).unwrap();
    let mut want = Stereo::default();
    let mut b = Stereo::default();
    while want.len() < frames {
        b.l.resize(1_000.min(frames - want.len()), 0.0);
        m.render(&mut b).unwrap();
        want.l.extend_from_slice(&b.l);
        want.r.extend_from_slice(&b.r);
    }
    assert!(got.l.iter().chain(&got.r).all(|v| v.is_finite()));
    assert_bits_eq("non-finite through priming", &want, &got);
    assert!(m.non_finite_total() >= 3, "{:?}", m.non_finite());
    assert_eq!(
        w.stats().non_finite,
        m.non_finite_total(),
        "the worklet counts what the range's mixer counts"
    );
}

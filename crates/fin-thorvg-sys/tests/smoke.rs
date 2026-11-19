//! The shim over the pinned thorvg (6D Task 22): the version, loading and frame counts, the
//! premultiplied RGBA8 it hands out in either canvas byte order, typed load errors, colour slots,
//! and expressions left out of the build (no JerryScript in the library). Every thorvg call holds
//! [`fin_thorvg_sys::LOCK`]: the library is built without thread support.

use std::ffi::{CStr, CString};
use std::ptr;
use std::sync::MutexGuard;

use fin_thorvg_sys as sys;

/// A loaded template under the lock, freed on drop.
struct Anim<'a> {
    raw: *mut sys::FinTvgAnim,
    _lock: &'a MutexGuard<'static, ()>,
}

fn lock() -> MutexGuard<'static, ()> {
    sys::LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn load<'a>(lock: &'a MutexGuard<'static, ()>, json: &[u8]) -> Result<Anim<'a>, i32> {
    let mut raw = ptr::null_mut();
    // SAFETY: `json` is valid for `len` bytes for the call (the shim copies it), `raw` is a valid
    // out pointer, and the caller holds `LOCK`.
    let rc = unsafe { sys::fin_tvg_load(json.as_ptr(), json.len(), &mut raw) };
    if rc != sys::OK {
        assert!(raw.is_null(), "a failed load hands out no handle");
        return Err(rc);
    }
    assert!(!raw.is_null());
    Ok(Anim { raw, _lock: lock })
}

impl Anim<'_> {
    fn info(&self) -> sys::FinTvgInfo {
        let mut info = sys::FinTvgInfo::default();
        // SAFETY: `self.raw` is a live handle from `fin_tvg_load`; `info` is a valid out pointer.
        let rc = unsafe { sys::fin_tvg_info(self.raw, &mut info) };
        assert_eq!(rc, sys::OK);
        info
    }

    fn set_slots(&mut self, json: &str) -> i32 {
        let json = CString::new(json).unwrap();
        // SAFETY: a live handle and a NUL-terminated string valid for the call.
        unsafe { sys::fin_tvg_set_slots(self.raw, json.as_ptr()) }
    }

    fn clear_slots(&mut self) -> i32 {
        // SAFETY: a live handle.
        unsafe { sys::fin_tvg_clear_slots(self.raw) }
    }

    fn render_as(&mut self, frame: u32, w: u32, h: u32, order: u32) -> Result<Vec<u8>, i32> {
        let mut out = vec![0xAAu8; (w * h * 4) as usize];
        // SAFETY: a live handle; `out` is valid for writes of `out.len()` bytes.
        let rc = unsafe {
            sys::fin_tvg_render(self.raw, frame, w, h, order, out.as_mut_ptr(), out.len())
        };
        if rc == sys::OK { Ok(out) } else { Err(rc) }
    }

    fn render(&mut self, frame: u32, w: u32, h: u32) -> Vec<u8> {
        self.render_as(frame, w, h, sys::ORDER_ABGR8888)
            .expect("renders")
    }
}

impl Drop for Anim<'_> {
    fn drop(&mut self) {
        // SAFETY: `self.raw` came from `fin_tvg_load` and is freed once, under the lock.
        unsafe { sys::fin_tvg_free(self.raw) }
    }
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    rgba[i..i + 4].try_into().unwrap()
}

/// A 100 × 100 rectangle centred on `(cx, 50)` filled with `colour` (Lottie `[r, g, b, a]`) at
/// `opacity` per cent; `extra` is spliced into the fill (a slot id, an expression).
fn square(cx: u32, colour: &str, opacity: u32, extra: &str) -> String {
    format!(
        r#"{{"ty":4,"ip":0,"op":10,"st":0,"sr":1,
          "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[{cx},50,0]}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
          "shapes":[{{"ty":"gr","it":[
            {{"ty":"rc","d":1,"p":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},"r":{{"a":0,"k":0}}}},
            {{"ty":"fl","c":{{"a":0,"k":{colour}{extra}}},"o":{{"a":0,"k":{opacity}}},"r":1}},
            {{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},
              "r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}}]}}]}}"#
    )
}

/// A 300 × 100, 30 fps, 10-frame composition of `layers` (topmost first).
fn comp(layers: &[String]) -> Vec<u8> {
    format!(
        r#"{{"v":"5.7.0","fr":30,"ip":0,"op":10,"w":300,"h":100,"nm":"t","ddd":0,"assets":[],"layers":[{}]}}"#,
        layers.join(",")
    )
    .into_bytes()
}

/// Opaque red on the left third, 50 % blue in the middle, nothing on the right.
fn red_and_blue() -> Vec<u8> {
    comp(&[
        square(50, "[1,0,0,1]", 100, ""),
        square(150, "[0,0,1,1]", 50, ""),
    ])
}

/// Premultiplied opaque red, premultiplied 50 % blue and transparent, as the shim must hand them
/// out. thorvg takes 50 % of 255 as 127 (it truncates 127.5).
const RED: [u8; 4] = [255, 0, 0, 255];
const HALF_BLUE: [u8; 4] = [0, 0, 127, 127];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

#[test]
fn version_pinned() {
    let _l = lock();
    // SAFETY: the shim returns a static NUL-terminated string.
    let v = unsafe { CStr::from_ptr(sys::fin_tvg_version()) };
    assert_eq!(v.to_str().unwrap(), sys::VERSION);
    assert_eq!(sys::VERSION, "1.1.3");
}

#[test]
fn load_minimal_lottie_and_count_frames() {
    let l = lock();
    let a = load(&l, &red_and_blue()).expect("a minimal template loads");
    let info = a.info();
    assert_eq!(info.frames, 10.0);
    assert!(
        (info.duration - 10.0 / 30.0).abs() < 1e-6,
        "{}",
        info.duration
    );
    assert_eq!((info.width, info.height), (300.0, 100.0));
}

#[test]
fn render_red_square_channel_order() {
    let l = lock();
    let mut a = load(&l, &red_and_blue()).unwrap();
    let (w, h) = (30, 10);
    let abgr = a.render_as(0, w, h, sys::ORDER_ABGR8888).unwrap();
    let argb = a.render_as(0, w, h, sys::ORDER_ARGB8888).unwrap();
    // Either canvas byte order comes out as the same premultiplied RGBA8.
    assert_eq!(abgr, argb);
    for (x, want) in [
        (2, RED),
        (5, RED),
        (15, HALF_BLUE),
        (12, HALF_BLUE),
        (25, CLEAR),
    ] {
        assert_eq!(px(&abgr, w, x, 5), want, "pixel ({x}, 5)");
    }
    // Not a stale buffer: a second render is the same bytes, and a frame out of range is refused.
    assert_eq!(a.render(0, w, h), abgr);
    // The info is the composition's, not the last render's size.
    assert_eq!((a.info().width, a.info().height), (300.0, 100.0));
    assert_eq!(
        a.render_as(10, w, h, sys::ORDER_ABGR8888),
        Err(sys::INVALID_ARGUMENT)
    );
}

#[test]
fn render_refuses_bad_sizes() {
    let l = lock();
    let mut a = load(&l, &red_and_blue()).unwrap();
    assert_eq!(
        a.render_as(0, 0, 10, sys::ORDER_ABGR8888),
        Err(sys::INVALID_ARGUMENT)
    );
    assert_eq!(a.render_as(0, 10, 10, 7), Err(sys::INVALID_ARGUMENT));
    assert_eq!(
        a.render_as(0, sys::MAX_SIDE + 1, 1, sys::ORDER_ABGR8888),
        Err(sys::INVALID_ARGUMENT)
    );
    let mut short = vec![0u8; 10 * 10 * 4 - 1];
    // SAFETY: a live handle; `short` is valid for `short.len()` bytes, which the shim must refuse.
    let rc = unsafe {
        sys::fin_tvg_render(
            a.raw,
            0,
            10,
            10,
            sys::ORDER_ABGR8888,
            short.as_mut_ptr(),
            short.len(),
        )
    };
    assert_eq!(rc, sys::INVALID_ARGUMENT);
    // Sizes change between renders (the raster ladder): the canvas follows.
    assert_eq!(px(&a.render(0, 60, 20), 60, 4, 10), RED);
    assert_eq!(px(&a.render(0, 3, 1), 3, 0, 0), RED);
}

#[test]
fn malformed_json_typed() {
    let l = lock();
    let good = red_and_blue();
    let cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"{not json".to_vec(),
        good[..good.len() / 2].to_vec(),
        b"[]".to_vec(),
        b"{\"v\":\"5.7.0\"}".to_vec(),
        (0..=255u8).cycle().take(4096).collect(),
        [&good[..], b" trailing"].concat(),
        [&good[..], b"}"].concat(),
        [&good[..], &good[..]].concat(),
    ];
    for c in cases {
        let got = load(&l, &c).err();
        assert!(
            got.is_some_and(|rc| rc != sys::OK),
            "{:?} loaded",
            String::from_utf8_lossy(&c[..c.len().min(32)])
        );
    }
}

#[test]
fn slot_colour_applied() {
    let l = lock();
    let json = comp(&[square(150, "[1,0,0,1]", 100, r#","sid":"fill""#)]);
    let mut a = load(&l, &json).unwrap();
    let (w, h) = (30, 10);
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), RED);
    assert_eq!(
        a.set_slots(r#"{"fill":{"p":{"a":0,"k":[0,1,0]}}}"#),
        sys::OK
    );
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), [0, 255, 0, 255]);
    // A second set replaces the first; clearing restores the template's own value.
    assert_eq!(
        a.set_slots(r#"{"fill":{"p":{"a":0,"k":[0,0,1]}}}"#),
        sys::OK
    );
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), [0, 0, 255, 255]);
    assert_eq!(a.clear_slots(), sys::OK);
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), RED);
    // Malformed slot JSON, or a slot the template does not have, is refused and leaves the slot
    // applied before.
    assert_eq!(
        a.set_slots(r#"{"fill":{"p":{"a":0,"k":[0,1,0]}}}"#),
        sys::OK
    );
    assert_ne!(a.set_slots("{oops"), sys::OK);
    assert_ne!(
        a.set_slots(r#"{"other":{"p":{"a":0,"k":[0,0,1]}}}"#),
        sys::OK
    );
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), [0, 255, 0, 255]);
    // The same slot twice is still that slot.
    assert_eq!(
        a.set_slots(r#"{"fill":{"p":{"a":0,"k":[0,1,0]}}}"#),
        sys::OK
    );
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), [0, 255, 0, 255]);
}

#[test]
fn expressions_not_compiled() {
    let l = lock();
    // SAFETY: no arguments; the answer is a compile-time constant of the library.
    assert_eq!(unsafe { sys::fin_tvg_expressions_supported() }, 0);
    // An expression that would turn the fill blue: the static value (red) is drawn instead.
    let expr = r#","x":"var $bm_rt; $bm_rt = [0, 0, 1, 1];""#;
    let mut a = load(&l, &comp(&[square(150, "[1,0,0,1]", 100, expr)])).unwrap();
    assert_eq!(px(&a.render(0, 30, 10), 30, 15, 5), RED);
    drop(a);
    drop(l);
    // No JerryScript in the built library: neither its symbols nor its strings.
    let lib = std::fs::read(env!("FIN_THORVG_LIB")).expect("build.rs names the static library");
    let has = |needle: &[u8]| lib.windows(needle.len()).any(|w| w == needle);
    assert!(
        has(b"fin_tvg_load") && has(b"tvg_engine_init"),
        "the scan sees the library's own symbols"
    );
    for js in [&b"jerry_"[..], b"jerryx_", b"ecma_", b"JERRY"] {
        assert!(
            !has(js),
            "{} is in the library",
            String::from_utf8_lossy(js)
        );
    }
    // And `nm`, where the platform has one, lists no such symbol.
    let nm = std::process::Command::new("nm")
        .arg(env!("FIN_THORVG_LIB"))
        .output();
    if let Ok(out) = nm
        && out.status.success()
    {
        let syms = String::from_utf8_lossy(&out.stdout);
        assert!(syms.contains("fin_tvg_load"), "nm lists the shim");
        assert!(!syms.contains("jerry"), "nm lists a JerryScript symbol");
    }
}

/// A 300 × 100 composition of one red square at `fr` fps from 0 to `op`, `w` × `h` (as JSON).
fn header(fr: &str, op: &str, w: &str, h: &str) -> Vec<u8> {
    let layer = square(150, "[1,0,0,1]", 100, "");
    format!(
        r#"{{"v":"5.7.0","fr":{fr},"ip":0,"op":{op},"w":{w},"h":{h},"nm":"t","ddd":0,"assets":[],"layers":[{layer}]}}"#
    )
    .into_bytes()
}

#[test]
fn template_metadata_validated() {
    let l = lock();
    for (fr, op, w, h, why) in [
        ("0", "10", "300", "100", "no frame rate (duration inf)"),
        ("-30", "10", "300", "100", "a negative frame rate"),
        ("30", "10", "-1", "100", "a negative width"),
        ("30", "10", "300", "0", "no height"),
        ("30", "10", "1e30", "100", "an absurd width"),
        ("30", "1e30", "300", "100", "1e30 frames"),
        (
            "1000",
            "1000001",
            "300",
            "100",
            "more than 1,000,000 frames",
        ),
        ("30", "108030", "300", "100", "longer than an hour"),
        // Past f64: the JSON check takes the grammar, thorvg reads infinity, the bound refuses it.
        ("30", "10", "1e400", "100", "an infinite width"),
        ("1e400", "10", "300", "100", "an infinite frame rate"),
    ] {
        let got = load(&l, &header(fr, op, w, h)).err();
        assert_eq!(got, Some(sys::INVALID_ARGUMENT), "{why} loaded");
    }
    // The bounds themselves load: 1,000,000 frames, an hour, 100,000 px a side.
    for (fr, op, w, h) in [
        ("1000", "1000000", "300", "100"),
        ("30", "108000", "300", "100"),
        ("30", "10", "100000", "100000"),
    ] {
        let a = load(&l, &header(fr, op, w, h)).expect("a template at the bounds loads");
        assert_eq!(a.info().frames, op.parse::<f32>().unwrap());
    }
    // The side has no lower bound but > 0: a tiny one still loads (the scale to a render size is
    // then past f32, not finite). Rendering it is still a defined answer, never a crash.
    let mut a = load(&l, &header("30", "10", "1e-40", "100")).expect("a 1e-40 px width loads");
    assert!(
        a.info().width > 0.0 && a.info().width < 1e-30,
        "{}",
        a.info().width
    );
    let got = a.render_as(0, 30, 10, sys::ORDER_ABGR8888);
    assert_eq!(
        got.as_ref().map(|p| p.len()).map_err(|e| *e),
        Ok(30 * 10 * 4)
    );
}

#[test]
fn malformed_slot_json_changes_nothing() {
    let l = lock();
    let json = comp(&[square(150, "[1,0,0,1]", 100, r#","sid":"fill""#)]);
    let mut a = load(&l, &json).unwrap();
    let (w, h) = (30, 10);
    let green = r#"{"fill":{"p":{"a":0,"k":[0,1,0]}}}"#;
    let blue = r#"{"fill":{"p":{"a":0,"k":[0,0,1]}}}"#;
    let bad = [
        // Truncated: thorvg's parser stops at the end and keeps what it read.
        r#"{"fill":{"p":{"a":0,"k":[0,0,1]}}"#.to_owned(),
        r#"{"fill":{"p":{"a":0,"k":[0,0,1]"#.to_owned(),
        // A complete document followed by more.
        format!("{blue} trailing"),
        format!("{blue}}}"),
        format!("{blue}{blue}"),
        format!("{blue},"),
        // Not JSON, though a lenient parser reads it.
        r#"{"fill":{"p":{"a":0,"k":[0,0,1,]}}}"#.to_owned(),
        r#"{"fill":{"p":{"a":0,"k":[0,0,1]},}}"#.to_owned(),
        r#"{'fill':{"p":{"a":0,"k":[0,0,1]}}}"#.to_owned(),
        r#"{"fill":{"p":{"a":0,"k":[0,0,01]}}}"#.to_owned(),
        r#"{"fill":{"p":{"a":0,"k":[0,0,1.]}}}"#.to_owned(),
        r#"{"fill":{"p":{"a":0,"k":[0,0,NaN]}}}"#.to_owned(),
        r#"{"fill":{"p":{"a":0,"k":[0,0,1]}} /* c */}"#.to_owned(),
        "{\"fi\tll\":{\"p\":{\"a\":0,\"k\":[0,0,1]}}}".to_owned(),
        r#"{"fill\q":{"p":{"a":0,"k":[0,0,1]}}}"#.to_owned(),
        // Not an object.
        String::new(),
        "   ".to_owned(),
        format!("[{blue}]"),
        r#""fill""#.to_owned(),
    ];
    // From the template's own values, and from an applied slot: a refused input draws as before.
    for before in [None, Some(green)] {
        assert_eq!(a.clear_slots(), sys::OK);
        if let Some(s) = before {
            assert_eq!(a.set_slots(s), sys::OK);
        }
        let want = a.render(0, w, h);
        for b in &bad {
            assert_eq!(a.set_slots(b), sys::INVALID_ARGUMENT, "{b:?} was taken");
            assert_eq!(a.render(0, w, h), want, "{b:?} changed the pixels");
        }
    }
    // Whitespace around a valid document is JSON.
    assert_eq!(a.set_slots(&format!(" \n\t{blue}\r\n ")), sys::OK);
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), [0, 0, 255, 255]);
}

/// The shim's JSON check agrees with serde_json (strict RFC 8259) on every prefix of documents
/// and on single-byte edits of them.
#[test]
fn json_check_agrees_with_serde_json() {
    let docs: Vec<Vec<u8>> = vec![
        red_and_blue(),
        br#"{"a":[1,-0.5e+3,2E-2,true,false,null,"x\"\\\/\b\f\n\r\t\u00e9\ud83d\ude00"],"b":{}}"#
            .to_vec(),
        "{\"é\":\"日本\",\"e\":[[],[{}]]}".as_bytes().to_vec(),
    ];
    let check = |b: &[u8]| {
        // SAFETY: `b` is valid for `b.len()` bytes for the call; the check reads nothing else.
        unsafe { sys::fin_tvg_json_check(b.as_ptr(), b.len()) == sys::OK }
    };
    let strict = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).is_ok();
    let mut n = 0;
    for d in &docs {
        assert!(check(d), "{:?}", String::from_utf8_lossy(d));
        for i in 0..=d.len() {
            let p = &d[..i];
            assert_eq!(
                check(p),
                strict(p),
                "prefix {:?}",
                String::from_utf8_lossy(p)
            );
            n += 1;
        }
        for i in 0..d.len().min(400) {
            for b in [
                b'x', b'"', b'}', b']', b',', b':', b'0', b' ', b'\\', 0x01, 0xC3, 0xFF,
            ] {
                let mut e = d.clone();
                e[i] = b;
                assert_eq!(check(&e), strict(&e), "{:?}", String::from_utf8_lossy(&e));
                n += 1;
            }
        }
    }
    assert!(n > 1000);
    // Nesting is bounded (a template deeper than this is no template).
    let deep = |n: usize| [vec![b'['; n], vec![b']'; n]].concat();
    assert!(check(&deep(sys::JSON_MAX_DEPTH as usize)));
    assert!(!check(&deep(sys::JSON_MAX_DEPTH as usize + 1)));
}

/// Where the shim's check deliberately differs from serde_json: it checks the grammar only, so a
/// number past f64 (`1e400`) is JSON to it (thorvg reads it as infinity, and the template bounds
/// refuse it where it matters), and it nests to [`sys::JSON_MAX_DEPTH`] (256), where serde_json
/// stops at 128.
#[test]
fn json_check_differs_from_serde_json_where_documented() {
    let check = |b: &[u8]| {
        // SAFETY: `b` is valid for `b.len()` bytes for the call; the check reads nothing else.
        unsafe { sys::fin_tvg_json_check(b.as_ptr(), b.len()) == sys::OK }
    };
    let strict = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).is_ok();
    for doc in [
        &b"[1e400]"[..],
        b"{\"a\":-1e400}",
        b"1E+400",
        b"[0.1e400,2]",
    ] {
        assert!(check(doc), "{:?}", String::from_utf8_lossy(doc));
        assert!(
            !strict(doc),
            "serde_json took {:?}",
            String::from_utf8_lossy(doc)
        );
    }
    // Still the grammar: these are not numbers at any magnitude.
    for doc in [&b"[1e]"[..], b"[1e+]", b"[Infinity]", b"[-]", b"[.1e400]"] {
        assert!(!check(doc), "{:?}", String::from_utf8_lossy(doc));
    }
    let deep = |n: usize| [vec![b'['; n], vec![b']'; n]].concat();
    let max = sys::JSON_MAX_DEPTH as usize;
    assert!(check(&deep(128)) && strict(&deep(127)));
    for n in 129..=max {
        assert!(check(&deep(n)), "depth {n}");
        assert!(!strict(&deep(n)), "serde_json took depth {n}");
    }
    assert!(!check(&deep(max + 1)));
    // Objects count as arrays do.
    let objects =
        |n: usize| [b"{\"a\":".repeat(n - 1), b"{}".to_vec(), b"}".repeat(n - 1)].concat();
    assert!(check(&objects(max)));
    assert!(!check(&objects(max + 1)));
    // A template carrying such a value loads: thorvg's reader takes the depth too.
    let l = lock();
    let mut t = red_and_blue();
    t.pop();
    let t = [t, b",\"meta\":".to_vec(), deep(max - 1), b"}".to_vec()].concat();
    let mut a = load(&l, &t).expect("a template nesting 256 deep loads");
    assert_eq!(px(&a.render(0, 30, 10), 30, 2, 5), RED);
}

/// A slot applied after a render is drawn on the very next render of the same frame: thorvg
/// skips a frame it is already on, which would keep a layer transform built before the slot.
#[test]
fn slot_change_redraws_the_same_frame() {
    let l = lock();
    let layer = square(150, "[1,0,0,1]", 100, "").replacen(
        "\"p\":{\"a\":0,\"k\":[150,50,0]}",
        "\"p\":{\"a\":0,\"k\":[150,50,0],\"sid\":\"pos\"}",
        1,
    );
    assert!(layer.contains("\"sid\":\"pos\""), "{layer}");
    let mut a = load(&l, &comp(&[layer])).unwrap();
    let (w, h) = (30, 10);
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), RED);
    assert_eq!(
        a.set_slots(r#"{"pos":{"p":{"a":0,"k":[50,50,0]}}}"#),
        sys::OK
    );
    let moved = a.render(0, w, h);
    assert_eq!(px(&moved, w, 5, 5), RED, "the slot's position is drawn");
    assert_eq!(px(&moved, w, 15, 5), CLEAR);
    // And back: clearing is drawn on the same frame too.
    assert_eq!(a.clear_slots(), sys::OK);
    assert_eq!(px(&a.render(0, w, h), w, 15, 5), RED);
}

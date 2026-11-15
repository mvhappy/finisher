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

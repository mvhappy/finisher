//! Any text is sanitised or refused with `SVG_UNSAFE` / `SVG_INVALID {reason}` (6D Decision 13);
//! a sanitised SVG has a size within the image bounds. The pre-pass (only ever in a worker) never
//! converts: it must answer quickly on any input (`-timeout=10` in the nightly run).
#![no_main]

use fin_graphics::svg::sanitise;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    match sanitise(&text) {
        Err(e) => {
            assert!(
                e.code == "SVG_UNSAFE" || e.code == "SVG_INVALID",
                "untyped error {e:?}"
            );
            assert!(e.details["reason"].is_string(), "{e:?}");
        }
        Ok(f) => {
            assert!((1..=32_768).contains(&f.size.width), "{f:?}");
            assert!((1..=32_768).contains(&f.size.height), "{f:?}");
        }
    }
});

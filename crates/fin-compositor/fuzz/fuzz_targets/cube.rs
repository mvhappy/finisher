//! Any text parses as a `.cube` LUT or fails with `LUT_INVALID {line, reason}`; a parsed LUT
//! holds what both compositors rely on (size 2…65, `size³` finite `f16`-exact entries, an
//! ordered finite domain).
#![no_main]

use fin_compositor::f16::f16_round;
use fin_compositor::lut_cube::parse_cube;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    match parse_cube(&text) {
        Err(e) => {
            assert_eq!(e.code, "LUT_INVALID", "untyped error {e:?}");
            assert!(e.details["line"].as_u64().is_some_and(|l| l >= 1), "{e:?}");
            assert!(e.details["reason"].is_string(), "{e:?}");
        }
        Ok(l) => {
            assert!((2..=65).contains(&l.size));
            assert_eq!(l.table.len(), (l.size as usize).pow(3));
            assert!(
                l.table
                    .iter()
                    .flatten()
                    .all(|&v| v.is_finite() && f16_round(v).to_bits() == v.to_bits())
            );
            let [lo, hi] = l.domain;
            assert!((0..3).all(|c| lo[c].is_finite() && hi[c].is_finite() && lo[c] < hi[c]));
        }
    }
});

//! `test-hooks` builds only: the faults a media job's tests name in an asset's fingerprint.
//! Hosts clear a worker's environment, so a test that needs a worker to stall or die names the
//! fault in the fingerprint, which reaches the worker in its params or manifest.
//!
//! Schema 9 takes from a client only `fp2:` or `blake3:` + 64 lower-case hex (arch D40), so a
//! fault is spelled as an `fp2` value: [`PREFIX`], the fault's code (2 hex), its count (2 hex,
//! `CrashAfter`'s `n`, else `00`) and 52 hex the test chooses (to tell its assets apart):
//!
//! | code | fault |
//! |------|-------|
//! | `01` | `Slow`: wait 300 ms at each step the kind names |
//! | `02` | `Crash`: abort where the kind opens its source |
//! | `03` | `CrashOnce`: abort the first attempt (the kind says where) |
//! | `04` | `CrashAck`: abort the first attempt once its item is answered |
//! | `05` | `CrashAlways`: abort every attempt |
//! | `06` | `CrashAfter(n)`: abort once `n` items of a first run are answered |
//!
//! The TS tests' `testFaultFp` (`apps/finisherd/test/support/media.ts`) builds the same values.

/// The marker every fault fingerprint starts with ("test fault").
pub(super) const PREFIX: &str = "fp2:7e57fa17";

/// A fault named by a fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FpFault {
    Slow,
    Crash,
    CrashOnce,
    CrashAck,
    CrashAlways,
    CrashAfter(u32),
}

/// The fault `fp` names, if it is a fault fingerprint with a known code.
pub(super) fn fault_of(fp: &str) -> Option<FpFault> {
    let rest = fp.strip_prefix(PREFIX)?;
    let n = u32::from_str_radix(rest.get(2..4)?, 16).ok()?;
    Some(match rest.get(0..2)? {
        "01" => FpFault::Slow,
        "02" => FpFault::Crash,
        "03" => FpFault::CrashOnce,
        "04" => FpFault::CrashAck,
        "05" => FpFault::CrashAlways,
        "06" => FpFault::CrashAfter(n),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: &str = "0000000000000000000000000000000000000000000000000000";

    #[test]
    fn fault_fingerprints_are_fp2_values() {
        for code in ["01", "02", "03", "04", "05", "06"] {
            let fp = format!("{PREFIX}{code}02{SEED}");
            let hex = fp.strip_prefix("fp2:").unwrap();
            assert_eq!(hex.len(), 64, "{fp}");
            assert!(
                hex.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
        }
    }

    #[test]
    fn each_code_names_its_fault() {
        let of = |code: &str, n: &str| fault_of(&format!("{PREFIX}{code}{n}{SEED}"));
        assert_eq!(of("01", "00"), Some(FpFault::Slow));
        assert_eq!(of("02", "00"), Some(FpFault::Crash));
        assert_eq!(of("03", "00"), Some(FpFault::CrashOnce));
        assert_eq!(of("04", "00"), Some(FpFault::CrashAck));
        assert_eq!(of("05", "00"), Some(FpFault::CrashAlways));
        assert_eq!(of("06", "02"), Some(FpFault::CrashAfter(2)));
        assert_eq!(of("06", "1a"), Some(FpFault::CrashAfter(26)));
        assert_eq!(of("07", "00"), None);
        assert_eq!(fault_of(&format!("fp2:{SEED}000000000000")), None);
        assert_eq!(fault_of("test-crash-a1"), None);
        assert_eq!(fault_of(PREFIX), None);
    }
}

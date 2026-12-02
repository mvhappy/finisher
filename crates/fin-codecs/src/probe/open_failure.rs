//! Whether a hardware encoder's failure to open for the probe's test clip says it cannot work
//! here (`definite`: the encoder is left out for good, its rows `none`) or may be the machine's
//! load (transient: retried once, then its rows `unknown` and the report provisional). #1018,
//! orch decision 2026-12-01 (c16833); spec 6 §26.6, Task 8's status, its *Timeouts* note.
//!
//! **Decided by status list**, per backend, never by whether the backend opened before: a
//! failure is definite only when it is on the list below; any other failure to open (a
//! session that could not be created, a property the session refused, a generic or
//! out-of-resources error) is transient. Under contention VideoToolbox hands out a session that
//! refuses a property (`kVTPropertyNotSupportedErr` -12900 on `quality`, #1018 c16810), so an
//! open failure alone is no evidence. A definite failure misread as transient costs little:
//! its rows say `unknown` (not confirmed, so no job counts on them) and the server probes
//! again a bounded number of times.
//!
//! | Backend | Definite (final `none`) |
//! |---|---|
//! | any | `CODEC_UNAVAILABLE` (the codec or profile has no encoder here, a policy refusal: any code but `ENCODE_FAILED`); `ENCODE_FAILED` refusing the configuration itself (`reason` `bFrames`, `size`, `rate`, `level`, `hardwareSession`) |
//! | VideoToolbox | status `kVTCouldNotFindVideoEncoderErr` (-12908); **not** `kVTVideoEncoderNotAvailableNowErr` (-12915, "not available now": transient although it reads `CODEC_UNAVAILABLE`) |
//! | Media Foundation (`mf-hw`: NVENC, QSV, AMF through their vendor MFTs; `mf-dx12`; `mf-ms`) | no MFT found or none to create (`CODEC_UNAVAILABLE`); HRESULT `MF_E_TOPO_CODEC_NOT_FOUND`, `MF_E_INVALIDMEDIATYPE`, `MF_E_UNSUPPORTED_D3D_TYPE`, `E_NOTIMPL`, `REGDB_E_CLASSNOTREG` |
//! | VA-API | none tested: Linux has no hardware encoder in the probe (VA-API decode is issue #18); `VA_STATUS_ERROR_UNSUPPORTED_PROFILE`/`_ENTRYPOINT` go on this list with it |
//!
//! A hang (`ENCODER_HUNG`) is not an open failure here: it has its own retry
//! (`probe::test_encoder`).

use fin_core::CoreError;
use serde_json::Value;

/// `kVTVideoEncoderNotAvailableNowErr`: the encoder is busy, not missing.
const VT_NOT_AVAILABLE_NOW: i64 = -12915;
/// VideoToolbox statuses that say the encoder does not exist here.
const VT_DEFINITE: [i64; 1] = [-12908];
/// Media Foundation HRESULTs that say the encoder cannot take this codec, type or device.
const MF_DEFINITE: [u32; 5] = [
    0xC00D_5212, // MF_E_TOPO_CODEC_NOT_FOUND
    0xC00D_36B4, // MF_E_INVALIDMEDIATYPE
    0xC00D_6D76, // MF_E_UNSUPPORTED_D3D_TYPE
    0x8000_4001, // E_NOTIMPL
    0x8004_0154, // REGDB_E_CLASSNOTREG
];
/// `ENCODE_FAILED` reasons that refuse the configuration itself: the same every time.
const CONFIG_REFUSED: [&str; 5] = ["bFrames", "size", "rate", "level", "hardwareSession"];

/// Whether `e`, a hardware encoder's failure to open, says it cannot work here (the module's
/// table); otherwise the failure is transient.
pub fn definite(e: &CoreError) -> bool {
    let d = &e.details;
    let status = d.get("status").and_then(Value::as_i64);
    if e.code != "ENCODE_FAILED" {
        return status != Some(VT_NOT_AVAILABLE_NOW);
    }
    let refused =
        (d.get("reason").and_then(Value::as_str)).is_some_and(|r| CONFIG_REFUSED.contains(&r));
    // An HRESULT is an `i32` on the wire (negative for a failure).
    let hresult = (d.get("hresult").and_then(Value::as_i64)).map(|h| h as i32 as u32);
    refused
        || status.is_some_and(|s| VT_DEFINITE.contains(&s))
        || hresult.is_some_and(|h| MF_DEFINITE.contains(&h))
}

#[cfg(test)]
mod tests {
    use super::definite;
    use fin_core::CoreError;
    use serde_json::json;

    fn failed(details: serde_json::Value) -> CoreError {
        CoreError::new("ENCODE_FAILED", "x").with_details(details)
    }

    #[test]
    fn the_table() {
        let unavailable = |status| {
            CoreError::new("CODEC_UNAVAILABLE", "x").with_details(json!({ "status": status }))
        };
        // Definite.
        assert!(definite(&unavailable(json!(-12908))));
        assert!(definite(&unavailable(json!(null))));
        assert!(definite(&failed(json!({ "reason": "size" }))));
        assert!(definite(&failed(
            json!({ "reason": "type", "hresult": 0xC00D_36B4_u32 as i32 })
        )));
        assert!(definite(&failed(
            json!({ "reason": "open", "hresult": 0x8004_0154_u32 as i32 })
        )));
        assert!(definite(&failed(json!({ "status": -12908 }))));
        // Transient.
        assert!(!definite(&unavailable(json!(-12915))));
        let property = json!({ "reason": "property", "property": "quality", "status": -12900 });
        assert!(!definite(&failed(property)));
        assert!(!definite(&failed(
            json!({ "status": -12902, "lost": false })
        )));
        assert!(!definite(&failed(
            json!({ "reason": "open", "hresult": 0x8000_4005_u32 as i32 })
        )));
        assert!(!definite(&failed(
            json!({ "reason": "device", "hresult": 0x8007_000E_u32 as i32 })
        )));
        assert!(!definite(&CoreError::new(
            "ENCODE_FAILED",
            "the encoder did not open"
        )));
    }
}

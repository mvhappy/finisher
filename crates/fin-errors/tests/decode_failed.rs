//! `DECODE_FAILED` declares every key its raise sites send (D51 Batch B review): the D3D11VA
//! decoder's guards (`fin-codecs` `d3d11va/guard.rs`, `mod.rs`, `download.rs`, `dxva/mod.rs`),
//! which the media worker relays into a job's reply, and the browser preview's notice. A typed
//! row refuses a key it does not declare, and strict mode (`FIN_STRICT_ERRORS=1`) turns such an
//! error into `INTERNAL`; the Windows-only decoder is checked here by the payloads it builds.

use fin_errors::find;
use serde_json::{Value, json};

fn ok(code: &str, v: Value) {
    (find(code).unwrap().check)(&v).unwrap_or_else(|m| panic!("{code} {v}: {m}"));
}

fn bad(code: &str, v: Value) {
    assert!(
        (find(code).unwrap().check)(&v).is_err(),
        "{code} accepted {v}"
    );
}

/// Each D3D11VA guard's details, as the guard builds them (`backend` first, then its own keys).
fn d3d11va_guards() -> Vec<(&'static str, Value)> {
    vec![
        // `array_size(0)`: `{count, max}`.
        (
            "array size",
            json!({ "backend": "d3d11va", "count": 0, "max": 2048 }),
        ),
        (
            "plan past the array",
            json!({
                "backend": "d3d11va", "width": 4096, "height": 2160,
                "arrayWidth": 1920, "arrayHeight": 1088,
            }),
        ),
        (
            "config index",
            json!({ "backend": "d3d11va", "config": 3, "configs": 2 }),
        ),
        (
            "staging not copied",
            json!({ "backend": "d3d11va", "surface": 5, "staging": "Copying(5)" }),
        ),
        (
            "odd size",
            json!({ "backend": "d3d11va", "width": 641, "height": 360 }),
        ),
        (
            "mapped extent",
            json!({ "backend": "d3d11va", "width": 1920, "height": 1080, "pitch": 1024 }),
        ),
        (
            "mapped bytes",
            json!({ "backend": "d3d11va", "bytes": 100, "extent": 3_110_400 }),
        ),
        (
            "plane read back",
            json!({
                "backend": "d3d11va", "width": 1920, "height": 1080,
                "lumaRows": 1000, "chromaRows": 540, "row": 1920,
            }),
        ),
        (
            "surface not in the array",
            json!({
                "backend": "d3d11va", "surface": 9, "count": 8, "width": 1920, "height": 1080,
            }),
        ),
        (
            "failed call",
            json!({ "backend": "d3d11va", "call": "GetDecoderBuffer", "hr": "0x80004003" }),
        ),
        (
            "buffer too small",
            json!({
                "backend": "d3d11va", "reason": "bufferTooSmall", "buffer": "Bitstream",
                "bytes": 4096, "size": 2048,
            }),
        ),
        (
            "surface without a DXVA index",
            json!({ "backend": "d3d11va", "reason": "surfaceIndex", "surface": 300 }),
        ),
        (
            "headers past the frame",
            json!({
                "backend": "d3d11va", "reason": "headerSize", "headers": 40, "bytes": 12,
            }),
        ),
        ("no surfaces", json!({ "backend": "d3d11va" })),
    ]
}

#[test]
fn the_d3d11va_guards_are_accepted() {
    for (what, details) in d3d11va_guards() {
        assert!(
            (find("DECODE_FAILED").unwrap().check)(&details).is_ok(),
            "{what}: {details}"
        );
    }
}

/// The media worker's relay adds the job's `job`, `asset` and `fix` to a failed job's error
/// (`fin-workers` `job_error`, the caller's `asset`): the guards pass through it unchanged.
#[test]
fn the_guards_pass_through_the_media_relay() {
    for (what, mut details) in d3d11va_guards() {
        let m = details.as_object_mut().unwrap();
        m.insert("job".into(), json!("job_1"));
        m.insert("asset".into(), json!("asset_1"));
        m.insert("fix".into(), json!("report it"));
        (find("DECODE_FAILED").unwrap().check)(&details)
            .unwrap_or_else(|m| panic!("{what}: {details}: {m}"));
    }
}

#[test]
fn the_other_backends_and_the_browser_keep_their_keys() {
    ok("DECODE_FAILED", json!({ "backend": "dav1d", "error": -12 }));
    ok(
        "DECODE_FAILED",
        json!({ "backend": "libvpx", "error": 7, "name": "VPX_CODEC_CORRUPT_FRAME", "detail": "x" }),
    );
    ok(
        "DECODE_FAILED",
        json!({ "reason": "missingReference", "slot": null }),
    );
    ok(
        "DECODE_FAILED",
        json!({ "backend": "mediafoundation", "frame": 3, "hresult": -2_005_270_523_i64 }),
    );
    ok(
        "DECODE_FAILED",
        json!({
            "asset": "asset_1", "tier": "540", "where": "client", "index": 12,
            "reason": "the decoder stopped",
        }),
    );
}

#[test]
fn an_undeclared_key_is_still_refused() {
    bad(
        "DECODE_FAILED",
        json!({ "backend": "d3d11va", "stagingg": "x" }),
    );
    bad(
        "DECODE_FAILED",
        json!({ "backend": "d3d11va", "max": 1, "bogus": 1 }),
    );
    // A declared key keeps its type.
    bad(
        "DECODE_FAILED",
        json!({ "backend": "d3d11va", "max": "2048" }),
    );
    bad(
        "DECODE_FAILED",
        json!({ "backend": "d3d11va", "staging": 1 }),
    );
    bad(
        "DECODE_FAILED",
        json!({ "backend": "d3d11va", "lumaRows": -1 }),
    );
}

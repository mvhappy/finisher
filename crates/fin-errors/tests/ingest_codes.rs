//! Remote ingest's codes (plan 2026-11-28-remote-ingest, Task 1): each row exists in the `ingest`
//! feature at the class the plan gives it (the exit code `fin` leaves with), and the typed ones
//! take their details and refuse a key they do not declare.

use fin_errors::{Class, find};
use serde_json::json;

#[test]
fn ingest_codes_registered() {
    use Class::*;
    let rows = [
        ("INGEST_NOT_FOUND", Validation),
        ("INGEST_OFFSET", Conflict),
        ("INGEST_BUSY", Unavailable),
        ("INGEST_PAUSED", Unavailable),
        ("INGEST_CHUNK_HASH", Validation),
        ("INGEST_HASH_MISMATCH", Conflict),
        ("INGEST_QUOTA", Unavailable),
        ("INGEST_TOO_MANY", Unavailable),
        ("INGEST_PLACE_REFUSED", Denied),
        ("INGEST_EXPIRED", Validation),
    ];
    for (code, class) in rows {
        let e = find(code).unwrap_or_else(|| panic!("{code} has no row"));
        assert_eq!(e.feature, "ingest", "{code}");
        assert_eq!(e.class, class, "{code}");
        assert!(!e.retired, "{code}");
    }
    // Reused from their features, not redeclared.
    for code in ["ASSET_TYPE_UNSUPPORTED", "PATH_NOT_ALLOWED"] {
        assert_ne!(find(code).unwrap().feature, "ingest", "{code}");
    }
}

#[test]
fn ingest_details_are_typed() {
    let ok = |code: &str, v: serde_json::Value| {
        let e = find(code).unwrap();
        (e.check)(&v).unwrap_or_else(|m| panic!("{code} {v}: {m}"));
    };
    let bad = |code: &str, v: serde_json::Value| {
        assert!(
            (find(code).unwrap().check)(&v).is_err(),
            "{code} accepted {v}"
        );
    };
    ok("INGEST_OFFSET", json!({"expected": 4096}));
    bad("INGEST_OFFSET", json!({"expected": 4096, "other": 1}));
    bad("INGEST_OFFSET", json!({}));
    ok("INGEST_PAUSED", json!({"projectId": "p"}));
    bad("INGEST_PAUSED", json!({}));
    ok(
        "INGEST_HASH_MISMATCH",
        json!({"expected": "blake3:aa", "actual": "blake3:bb"}),
    );
    bad("INGEST_HASH_MISMATCH", json!({"expected": "blake3:aa"}));
    for reason in ["file", "device", "server", "disk"] {
        ok(
            "INGEST_QUOTA",
            json!({"reason": reason, "limit": 10, "needed": 20}),
        );
    }
    bad(
        "INGEST_QUOTA",
        json!({"reason": "other", "limit": 10, "needed": 20}),
    );
    ok("INGEST_TOO_MANY", json!({"limit": 8}));
    for reason in ["symlink", "notAFolder", "outsideRoot", "rootMoved", "name"] {
        ok("INGEST_PLACE_REFUSED", json!({"reason": reason}));
    }
    bad("INGEST_PLACE_REFUSED", json!({"reason": "nope"}));
    // A new code is never `Open` (`catalogue.rs`): the ones with little to say name what the
    // caller sent, which is the same for an unknown session, another device's and a wrong token.
    for code in ["INGEST_NOT_FOUND", "INGEST_BUSY", "INGEST_EXPIRED"] {
        ok(code, json!({"session": "01jf0000000000000000000001"}));
        bad(code, json!({}));
        bad(code, json!({"session": "s", "device": "d"}));
        assert!(!find(code).unwrap().open, "{code}");
    }
    ok("INGEST_CHUNK_HASH", json!({"offset": 0}));
    bad("INGEST_CHUNK_HASH", json!({}));
    assert!(!find("INGEST_CHUNK_HASH").unwrap().open);
}

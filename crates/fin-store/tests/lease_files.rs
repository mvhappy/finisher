//! U2 stage 3 Task 1: the `leases/` layout and its codecs (spec 4 §4.9.3 "Layout", §3.5
//! "Files", §4.9.2 "Privacy", §4.9.4 `relayFor`). Nothing writes `leases/` yet; these tests
//! pin the names, the record v4 and beat v1 codecs, and that no raw server id reaches a byte
//! they write.

use fin_store::devices::device_hash;
use fin_store::lease::beat::{self, Beat};
use fin_store::lease::claim;
use fin_store::lease::names::{self, Claims, LeaseFile};
use fin_store::lease::record::{self, BranchRecord, LeaseRecord, RECORD_SIZE};

const PROJECT: &str = "01jprojectprojectprojectpr";
const SERVER: &str = "01jserverserverserverserve";
const RUN: &str = "01jrunrunrunrunrunrunrunru";

fn own() -> String {
    names::own_id(PROJECT, SERVER)
}

/// Checks §3.5's framing: compact JSON, `\n`, CRC-32C as 8 lowercase hex, `\n`, spaces to 512.
fn assert_framed(bytes: &[u8]) -> &[u8] {
    assert_eq!(bytes.len(), RECORD_SIZE);
    let n = bytes.iter().position(|b| *b == b'\n').unwrap();
    let body = &bytes[..n];
    let crc = std::str::from_utf8(&bytes[n + 1..n + 9]).unwrap();
    assert_eq!(crc, format!("{:08x}", crc32c::crc32c(body)));
    assert_eq!(bytes[n + 9], b'\n');
    assert!(bytes[n + 10..].iter().all(|b| *b == b' '));
    body
}

fn body_json(bytes: &[u8]) -> serde_json::Map<String, serde_json::Value> {
    serde_json::from_slice(assert_framed(bytes)).unwrap()
}

/// The body's keys in the order they were written.
fn keys_in_order(bytes: &[u8]) -> Vec<String> {
    let body = std::str::from_utf8(assert_framed(bytes)).unwrap();
    let mut keys: Vec<(usize, String)> = body_json(bytes)
        .keys()
        .map(|k| (body.find(&format!("\"{k}\":")).unwrap(), k.clone()))
        .collect();
    keys.sort();
    keys.into_iter().map(|(_, k)| k).collect()
}

fn branch_record() -> BranchRecord {
    BranchRecord::new(&own(), RUN, 7, &own(), 1_700_000_000_123)
}

#[test]
fn record_v4_round_trips_in_512_framed_bytes() {
    let r = branch_record();
    let bytes = record::encode_branch(&r);
    let body = body_json(&bytes);
    assert_eq!(
        keys_in_order(&bytes),
        [
            "magic",
            "version",
            "serverId",
            "run",
            "epoch",
            "holder",
            "stampServerMs"
        ]
    );
    assert_eq!(body["magic"], "finisher-lease");
    assert_eq!(body["version"], 4);
    assert_eq!(record::decode_branch(&bytes), Some(r.clone()));

    let mut released = r.clone();
    released.released = true;
    let bytes = record::encode_branch(&released);
    assert_eq!(body_json(&bytes)["released"], true);
    assert_eq!(record::decode_branch(&bytes), Some(released));
}

#[test]
fn relay_for_is_an_optional_field_of_the_v4_record() {
    let mut r = branch_record();
    r.relay_for = Some(device_hash(PROJECT, "01jotherdeviceotherdevice0"));
    let bytes = record::encode_branch(&r);
    assert_eq!(body_json(&bytes)["relayFor"], r.relay_for.clone().unwrap());
    assert_eq!(record::decode_branch(&bytes), Some(r));
    assert!(!body_json(&record::encode_branch(&branch_record())).contains_key("relayFor"));
}

/// A body framed as §3.5 says, whatever it holds.
fn framed(body: serde_json::Value) -> [u8; RECORD_SIZE] {
    record::frame(&serde_json::to_vec(&body).unwrap()).unwrap()
}

#[test]
fn a_v4_record_without_run_or_stamp_is_refused() {
    let full = serde_json::json!({
        "magic": "finisher-lease", "version": 4, "serverId": own(), "run": RUN, "epoch": 3,
        "holder": own(), "stampServerMs": 5,
    });
    assert!(record::decode_branch(&framed(full.clone())).is_some());
    for missing in ["run", "stampServerMs", "serverId", "holder", "epoch"] {
        let mut v = full.clone();
        v.as_object_mut().unwrap().remove(missing);
        assert_eq!(record::decode_branch(&framed(v)), None, "{missing}");
    }
    for (key, bad) in [
        ("version", serde_json::json!(1)),
        ("version", serde_json::json!(5)),
        ("magic", serde_json::json!("finisher-beat")),
        ("run", serde_json::json!("")),
    ] {
        let mut v = full.clone();
        v[key] = bad;
        assert_eq!(record::decode_branch(&framed(v)), None, "{key}");
    }
    // A torn read (bad CRC) of a valid record.
    let mut bytes = record::encode_branch(&branch_record());
    bytes[20] ^= 1;
    assert_eq!(record::decode_branch(&bytes), None);
}

#[test]
fn v1_stays_readable_and_the_versions_never_cross() {
    let v1 = LeaseRecord::new(SERVER, 2, 9, "host (finisher 1.0)", 42);
    let v1_bytes = record::encode(&v1);
    assert_eq!(record::decode(&v1_bytes), Some(v1));
    assert_eq!(record::decode_branch(&v1_bytes), None);
    let v4_bytes = record::encode_branch(&branch_record());
    assert_eq!(record::decode(&v4_bytes), None);
}

#[test]
fn beat_v1_round_trips_in_512_framed_bytes_without_a_holder() {
    let b = Beat::new(&own(), RUN, 12, 1_700_000_000_456);
    let bytes = beat::encode(&b);
    let body = body_json(&bytes);
    assert_eq!(
        keys_in_order(&bytes),
        [
            "magic",
            "version",
            "serverId",
            "run",
            "beat",
            "probeServerMs"
        ]
    );
    assert_eq!(body["magic"], "finisher-beat");
    assert_eq!(body["version"], 1);
    assert_eq!(beat::decode(&bytes), Some(b));
    // A beat is not a record, and a record is not a beat.
    assert_eq!(record::decode_branch(&bytes), None);
    assert_eq!(beat::decode(&record::encode_branch(&branch_record())), None);

    let full = serde_json::json!({
        "magic": "finisher-beat", "version": 1, "serverId": own(), "run": RUN, "beat": 1,
        "probeServerMs": 5,
    });
    assert!(beat::decode(&framed(full.clone())).is_some());
    for missing in ["run", "beat", "probeServerMs", "serverId"] {
        let mut v = full.clone();
        v.as_object_mut().unwrap().remove(missing);
        assert_eq!(beat::decode(&framed(v)), None, "{missing}");
    }
    let mut v = full;
    v["version"] = serde_json::json!(2);
    assert_eq!(beat::decode(&framed(v)), None);
}

#[test]
fn lease_file_names() {
    assert_eq!(names::LEASES_DIR, "leases");
    assert_eq!(names::RECORD, "lease.json");
    assert_eq!(record::FILE, names::RECORD);
    assert_eq!(names::branch_record("main"), "main.json");
    assert_eq!(names::branch_record("br12_k3m9"), "br12_k3m9.json");
    assert_eq!(names::branch_claim("main", 3), "main.claim-00000003");
    assert_eq!(names::branch_claim("br4", 12), "br4.claim-00000012");
    let h = own();
    assert_eq!(names::beat(&h), format!("{h}.beat"));
    assert_eq!(names::probe(&h), format!("lease.probe-{h}"));
    assert_eq!(
        names::parse_probe(&format!("lease.probe-{h}")),
        Some(h.as_str())
    );
    // Today's project claims are unchanged.
    assert_eq!(names::project_claim(1), "lease.claim-00000001");
    assert_eq!(claim::claim_name(1), names::project_claim(1));
    assert_eq!(Claims::Project.name(5), "lease.claim-00000005");
    assert_eq!(Claims::Branch("br2").name(5), "br2.claim-00000005");
    assert_eq!(Claims::Branch("br2").parse("br2.claim-00000005"), Some(5));
    assert_eq!(Claims::Branch("br2").parse("br3.claim-00000005"), None);
    assert_eq!(Claims::Branch("br2").parse("br2.claim-5"), None);
    assert_eq!(Claims::Project.parse("lease.claim-00000005"), Some(5));
}

/// A branch id and a device hash never collide as a name: every name parses back to its own
/// kind and owner, and nothing else in `leases/` parses.
#[test]
fn branch_ids_and_device_hashes_never_collide() {
    let branches = ["main", "br1", "br12", "br12_k3m9", "br99999_zzzz"];
    let hashes = [own(), "0".repeat(64), "f".repeat(64), device_hash("x", "y")];
    for b in branches {
        assert!(names::is_branch_id(b) && !names::is_device_hash(b), "{b}");
        assert_eq!(
            names::parse_leases_entry(&names::branch_record(b)),
            Some(LeaseFile::Record(b.to_string()))
        );
        assert_eq!(
            names::parse_leases_entry(&names::branch_claim(b, 8)),
            Some(LeaseFile::Claim(b.to_string(), 8))
        );
        assert_eq!(names::parse_leases_entry(&format!("{b}.beat")), None);
    }
    for h in &hashes {
        assert!(names::is_device_hash(h) && !names::is_branch_id(h), "{h}");
        assert_eq!(
            names::parse_leases_entry(&names::beat(h)),
            Some(LeaseFile::Beat(h.clone()))
        );
        assert_eq!(names::parse_leases_entry(&format!("{h}.json")), None);
        assert_eq!(
            names::parse_leases_entry(&format!("{h}.claim-00000001")),
            None
        );
    }
    for other in [
        "",
        ".json",
        "Main.json",
        "br.json",
        "br1_K3M9.json",
        "main.claim-1",
        "main.claim-000000001",
        "main.json.tmp",
        "lease.json",
        "lease.claim-00000001",
        ".beat",
        &format!("{}.beat", "a".repeat(63)),
        &format!("{}.beat", "A".repeat(64)),
        &format!("{}.beat", "g".repeat(64)),
        &format!("{SERVER}.beat"),
    ] {
        assert_eq!(names::parse_leases_entry(other), None, "{other:?}");
    }
    assert_eq!(names::parse_probe("lease.probe-"), None);
}

#[test]
fn own_id_is_the_device_hash() {
    assert_eq!(own(), device_hash(PROJECT, SERVER));
    assert!(names::is_device_hash(&own()));
    assert_ne!(names::own_id("other", SERVER), own());
}

/// §4.9.2 "Privacy": the record's `serverId` and `holder`, the beat's `serverId` and a branch
/// claim's contents are the device hash, and no byte the new codecs or names write holds the
/// raw server id. The codecs refuse a raw id where a hash belongs.
#[test]
fn no_raw_server_id_in_any_byte_the_new_codecs_write() {
    let raw = SERVER.as_bytes();
    let contains = |hay: &[u8]| hay.windows(raw.len()).any(|w| w == raw);
    let mut r = branch_record();
    r.relay_for = Some(device_hash(PROJECT, "01jotherdeviceotherdevice0"));
    r.released = true;
    let record_bytes = record::encode_branch(&r);
    assert_eq!(body_json(&record_bytes)["serverId"], own());
    assert_eq!(body_json(&record_bytes)["holder"], own());
    let beat_bytes = beat::encode(&Beat::new(&own(), RUN, 1, 2));
    assert_eq!(body_json(&beat_bytes)["serverId"], own());

    let tmp = tempfile::tempdir().unwrap();
    let leases = tmp.path().join(names::LEASES_DIR);
    std::fs::create_dir(&leases).unwrap();
    let c = claim::claim_next_in(&leases, Claims::Branch("main"), 0, &own()).unwrap();
    assert_eq!(c.epoch, 1);
    assert_eq!(
        claim::owner_in(&leases, Claims::Branch("main"), 1).as_deref(),
        Some(own().as_str())
    );
    let claim_bytes = std::fs::read(leases.join(names::branch_claim("main", 1))).unwrap();
    assert_eq!(claim_bytes, own().as_bytes());

    for (what, bytes) in [
        ("record", &record_bytes[..]),
        ("beat", &beat_bytes[..]),
        ("claim", &claim_bytes[..]),
        ("beat name", names::beat(&own()).as_bytes()),
        ("probe name", names::probe(&own()).as_bytes()),
    ] {
        assert!(!contains(bytes), "{what} holds the raw server id");
    }

    // A raw id where a device hash belongs does not decode.
    let raw_record = serde_json::json!({
        "magic": "finisher-lease", "version": 4, "serverId": SERVER, "run": RUN, "epoch": 3,
        "holder": own(), "stampServerMs": 5,
    });
    assert_eq!(record::decode_branch(&framed(raw_record.clone())), None);
    let mut raw_holder = raw_record;
    raw_holder["serverId"] = own().into();
    raw_holder["holder"] = "host (finisher 1.0)".into();
    assert_eq!(record::decode_branch(&framed(raw_holder.clone())), None);
    let mut raw_relay = raw_holder;
    raw_relay["holder"] = own().into();
    raw_relay["relayFor"] = SERVER.into();
    assert_eq!(record::decode_branch(&framed(raw_relay)), None);
    let raw_beat = serde_json::json!({
        "magic": "finisher-beat", "version": 1, "serverId": SERVER, "run": RUN, "beat": 1,
        "probeServerMs": 5,
    });
    assert_eq!(beat::decode(&framed(raw_beat)), None);
}

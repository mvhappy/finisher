//! `media.capabilities` v2 types (plan 6B-1 Task 2): wire names and round trips.

use fin_media::backend::VendorClass;
use fin_media::jobs::{
    AdapterId, AudioCodecCaps, BackendAvoid, BackendRef, Batch, CapBackend, CapLevel, CodecCaps,
    Direction, DroppedDecoder, EncoderCaps, ExcludedEncoder, ExclusionReason, Guidance,
    GuidanceCode, MediaCapabilities, Profile, WorkerInfo, WorkerSandbox,
};
use fin_media::{AudioCodec, VideoCodec};
use serde_json::json;

fn report() -> MediaCapabilities {
    MediaCapabilities {
        codecs: vec![
            CodecCaps {
                codec: VideoCodec::Hevc,
                profile: Some(Profile::Main10),
                bit_depth: Some(10),
                decode: CapLevel::Hw,
                encode: CapLevel::None,
                backends: vec![CapBackend {
                    name: "mf-hw".into(),
                    class: VendorClass::Gpu,
                    direction: Direction::Decode,
                    hw: true,
                }],
                guidance: vec![Guidance {
                    code: GuidanceCode::CodecPlugin,
                    batch: None,
                    direction: None,
                    fix: "install the codec plugin".into(),
                }],
            },
            CodecCaps {
                codec: VideoCodec::H264,
                profile: None,
                bit_depth: None,
                decode: CapLevel::None,
                encode: CapLevel::None,
                backends: vec![],
                guidance: vec![Guidance {
                    code: GuidanceCode::LaterBatch,
                    batch: Some(Batch::B6g),
                    direction: None,
                    fix: "arrives with 6G".into(),
                }],
            },
        ],
        audio: vec![AudioCodecCaps {
            codec: AudioCodec::Aac,
            profile: None,
            decode: CapLevel::None,
            encode: CapLevel::None,
            backends: vec![],
            guidance: vec![Guidance {
                code: GuidanceCode::LaterBatch,
                batch: Some(Batch::B6c),
                direction: None,
                fix: "arrives with the audio batch".into(),
            }],
        }],
        encoders: vec![EncoderCaps {
            backend: "mf-hw".into(),
            class: VendorClass::Gpu,
            codec: VideoCodec::H264,
            hw: true,
            intra_only: true,
            intra_fps: Some(480),
            session_limit: Some(2),
            adapter: Some(AdapterId {
                vendor_id: 0x1002,
                device_id: 0x7550,
                driver_major: Some(32),
            }),
            env_id: Some("0123456789abcdef".into()),
            export_quality: None,
        }],
        excluded: vec![ExcludedEncoder {
            backend: "mf-hw".into(),
            class: VendorClass::Gpu,
            codec: VideoCodec::H264,
            reason: ExclusionReason::Hung,
            code: "ENCODER_HUNG".into(),
        }],
        dropped: vec![DroppedDecoder {
            backend: "videotoolbox".into(),
            class: VendorClass::Os,
            codec: VideoCodec::Av1,
            reason: ExclusionReason::Failed,
        }],
        provisional: true,
        gpu: None,
        worker: WorkerInfo {
            version: "0.0.0".into(),
            render_version: 1,
            sandbox: WorkerSandbox::Landlock,
            shader_digest: None,
            quality_check: None,
        },
    }
}

#[test]
fn v2_round_trips_with_camel_case_wire_names() {
    let r = report();
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["codecs"][0]["profile"], "main10");
    assert_eq!(v["codecs"][0]["bitDepth"], 10);
    assert_eq!(v["codecs"][0]["decode"], "hw");
    assert_eq!(v["codecs"][0]["backends"][0]["class"], "gpu");
    assert_eq!(
        v["codecs"][1]["guidance"][0],
        json!({"code": "laterBatch", "batch": "6G", "fix": "arrives with 6G"})
    );
    assert!(v["codecs"][1].get("profile").is_none());
    assert_eq!(v["encoders"][0]["sessionLimit"], 2);
    assert_eq!(
        v["encoders"][0]["adapter"],
        json!({"vendorId": 4098, "deviceId": 30032, "driverMajor": 32})
    );
    assert_eq!(v["worker"]["sandbox"], "landlock");
    assert_eq!(v["audio"][0]["codec"], "aac");
    assert_eq!(v["audio"][0]["guidance"][0]["batch"], "6C");
    assert_eq!(v["encoders"][0]["hw"], true);
    assert_eq!(
        v["excluded"][0],
        json!({"backend": "mf-hw", "class": "gpu", "codec": "h264", "reason": "hung", "code": "ENCODER_HUNG"})
    );
    assert_eq!(
        v["dropped"][0],
        json!({"backend": "videotoolbox", "class": "os", "codec": "av1", "reason": "failed"})
    );
    assert_eq!(v["provisional"], true);
    assert_eq!(
        serde_json::to_value(Profile::Main422_10).unwrap(),
        "main422_10"
    );
    let back: MediaCapabilities = serde_json::from_value(v).unwrap();
    assert_eq!(back, r);
    assert_eq!(back.rows(VideoCodec::Hevc).count(), 1);
}

#[test]
fn empty_guidance_is_left_out_and_reads_back() {
    let mut r = report();
    r.codecs[0].guidance.clear();
    r.excluded.clear();
    r.dropped.clear();
    r.provisional = false;
    let v = serde_json::to_value(&r).unwrap();
    assert!(v["codecs"][0].get("guidance").is_none());
    for absent in ["excluded", "dropped", "provisional"] {
        assert!(v.get(absent).is_none(), "{absent}");
    }
    assert_eq!(serde_json::from_value::<MediaCapabilities>(v).unwrap(), r);
}

#[test]
fn the_schema_names_the_v2_types() {
    let s = serde_json::to_value(schemars::schema_for!(MediaCapabilities)).unwrap();
    let defs = s["$defs"].as_object().unwrap();
    for name in [
        "CodecCaps",
        "EncoderCaps",
        "Guidance",
        "GuidanceCode",
        "CapBackend",
        "WorkerInfo",
        "AdapterId",
        "Batch",
    ] {
        assert!(defs.contains_key(name), "{name}");
    }
}

#[test]
fn profiles_from_stream_numbers() {
    use fin_media::Chroma::{Yuv420, Yuv422};
    let of = |c, f: &[u8; 4], p, d, ch| Profile::of(c, *f, p, d, ch);
    assert_eq!(
        of(VideoCodec::H264, b"avc1", Some(100), 8, Yuv420),
        Some(Profile::High)
    );
    assert_eq!(
        of(VideoCodec::H264, b"avc1", Some(122), 10, Yuv422),
        Some(Profile::High422)
    );
    assert_eq!(
        of(VideoCodec::H264, b"avc1", Some(244), 8, Yuv420),
        Some(Profile::Other)
    );
    assert_eq!(
        of(VideoCodec::Hevc, b"hvc1", Some(2), 10, Yuv420),
        Some(Profile::Main10)
    );
    assert_eq!(
        of(VideoCodec::Hevc, b"hvc1", Some(4), 10, Yuv422),
        Some(Profile::Main422_10)
    );
    assert_eq!(
        of(VideoCodec::Hevc, b"hvc1", Some(4), 12, Yuv422),
        Some(Profile::Other)
    );
    assert_eq!(
        of(VideoCodec::Av1, b"av01", Some(0), 10, Yuv420),
        Some(Profile::Main)
    );
    assert_eq!(
        of(VideoCodec::Vp9, b"vp09", Some(2), 10, Yuv420),
        Some(Profile::Profile2)
    );
    assert_eq!(
        of(VideoCodec::ProRes, b"ap4x", None, 12, Yuv422),
        Some(Profile::ProRes4444)
    );
    assert_eq!(
        of(VideoCodec::ProRes, b"apcn", None, 10, Yuv422),
        Some(Profile::ProRes422)
    );
    assert_eq!(of(VideoCodec::H264, b"avc1", None, 8, Yuv420), None);
}

#[test]
fn the_avoid_set_is_the_dropped_decoders_and_the_excluded_encoders() {
    let a = report().avoid();
    let r = |backend: &str, codec| BackendRef {
        backend: backend.into(),
        codec,
    };
    assert_eq!(a.decoders, [r("videotoolbox", VideoCodec::Av1)]);
    assert_eq!(a.encoders, [r("mf-hw", VideoCodec::H264)]);
    assert!(a.decoder("videotoolbox", VideoCodec::Av1));
    assert!(!a.decoder("videotoolbox", VideoCodec::H264));
    assert!(a.encoder("mf-hw", VideoCodec::H264));
    assert!(!a.encoder("videotoolbox", VideoCodec::H264));
    // The wire form `extra.avoid` carries; empty lists are left out, unknown fields refused.
    assert_eq!(
        serde_json::to_value(&a).unwrap(),
        json!({"decoders": [{"backend": "videotoolbox", "codec": "av1"}],
               "encoders": [{"backend": "mf-hw", "codec": "h264"}]})
    );
    assert_eq!(
        serde_json::to_value(BackendAvoid::default()).unwrap(),
        json!({})
    );
    assert!(BackendAvoid::default().is_empty());
    assert!(serde_json::from_value::<BackendAvoid>(json!({"decoder": []})).is_err());
}

/// A guidance line from before `direction` (an answer cached by an older worker) reads as one
/// about both directions.
#[test]
fn guidance_without_direction_is_about_both() {
    let g: Guidance = serde_json::from_value(serde_json::json!({
        "code": "codecPlugin",
        "fix": "install the codec plugin"
    }))
    .unwrap();
    assert_eq!(g.direction, None);
    assert!(g.about(Direction::Decode) && g.about(Direction::Encode));
    let enc: Guidance = serde_json::from_value(serde_json::json!({
        "code": "codecPlugin", "direction": "encode", "fix": "x"
    }))
    .unwrap();
    assert!(enc.about(Direction::Encode) && !enc.about(Direction::Decode));
}

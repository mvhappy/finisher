//! The media results' mirrors (`media_wire_out.rs`, `media_result_out.rs`) against the model
//! contract they mirror (#740 review O1): each mirror's keys are its definition's in
//! `packages/core-types/schema/fin-core.schema.json`, after the answers' renames (#571, #771;
//! `media_wire.rs`, `wire-names.ts`). A worker type that gains or renames a key fails here before
//! a test's output check meets it.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde_json::Value;

use super::results::*;
use super::*;

/// The model contract's definitions.
fn model() -> Value {
    let doc: Value = serde_json::from_str(include_str!(
        "../../../../packages/core-types/schema/fin-core.schema.json"
    ))
    .expect("the model contract parses");
    doc["$defs"].clone()
}

fn keys(schema: &Value) -> BTreeSet<String> {
    schema["properties"]
        .as_object()
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

/// The mirror `T`'s keys, and the definition's after `renames` (stored, wire).
fn pair<T: JsonSchema>(
    defs: &Value,
    name: &str,
    renames: &[(&str, &str)],
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mirror =
        serde_json::to_value(schemars::schema_for!(T)).expect("a mirror's schema serializes");
    let def = &defs[name];
    assert!(
        def.is_object(),
        "{name} is no definition of the model contract"
    );
    let mut want = keys(def);
    for (stored, wire) in renames {
        assert!(want.remove(*stored), "{name} has no stored key {stored}");
        want.insert((*wire).to_string());
    }
    (keys(&mirror), want)
}

macro_rules! mirrors {
    ($defs:expr, $($t:ident $([$($from:literal => $to:literal),*])?;)*) => {{
        let mut wrong = Vec::new();
        $(
            let (got, want) = pair::<$t>(&$defs, stringify!($t), &[$($(($from, $to)),*)?]);
            if got != want {
                wrong.push(format!("{}: mirror {:?}, model contract {:?}", stringify!($t), got, want));
            }
        )*
        wrong
    }};
}

#[test]
fn each_mirror_has_its_definitions_keys_after_the_renames() {
    let defs = model();
    let wrong = mirrors!(defs,
        GpuAdapter ["device" => "deviceId"];
        LookFrame ["file" => "path", "plan" => "planDigest"];
        LookProxyFallback; LookNotice; LookSkipped; LookStats;
        ListenStats ["range" => "loudnessRange"];
        ListenClipped ["firstAt" => "firstPosition"];
        ListenSpan; ListenMoment; ListenTrack; ListenJobStats;
        HdrInfo;
        MasteringDisplay ["primaries" => "displayPrimaries"];
        ContentLight; DolbyVision; Guidance; CapBackend;
        CodecCaps ["profile" => "codecProfile"];
        AudioCodecCaps ["profile" => "codecProfile"];
        AdapterId;
        ExportQuality ["guidance" => "qualityGuidance"];
        EncoderCaps; ExcludedEncoder; DroppedDecoder; WorkerInfo;
        ExportFile; ReportRange; FrameQuality; ReportVerify; FellBack; PlanSample;
        ReportDigests ["plan" => "planDigest", "mix" => "mixDigest"];
        PreflightReport;
        LoudnessMeasured ["range" => "loudnessRange"];
        LoudnessTarget;
        ReportLoudness ["before" => "measuredBefore", "after" => "measuredAfter", "target" => "loudnessTarget"];
        ReportAudio ["encoder" => "encoderName", "rate" => "sampleRate"];
        QualityWorst;
        ReportVideo ["encoder" => "encoderName", "profile" => "codecProfile"];
        TemplateRef ["version" => "templateVersion"];
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

//! Format templates as data (spec §9.2; 6E plan Decisions 2–4).
//!
//! A template is a JSON file: container, video codec and profile, size, rate control, GOP and
//! encoder preset, audio codec and bitrate, the loudness target and true-peak ceiling (either
//! may be absent; `loudness: null` asks for no loudness processing) and a caption safe-zone
//! preset. The rate is always the timeline's. A template names capabilities, never a backend: a
//! backend field is an unknown field, refused. HEVC parses (the codec plugin may produce it) and
//! is refused by the encoder choice, not here (owner decision 9); any other video codec, and any
//! audio codec but AAC-LC and Opus, is `EXPORT_TEMPLATE_UNSUPPORTED {reason: codec}`.
//!
//! [`parse`] (and [`parse_bytes`]) is the one entry every template goes through: the
//! first-party files below (`templates/*.json`, compiled in and parsed once) and, from Task 2b,
//! a content pack's `formatTemplates` at install (owner answer 6 (b)). It is a pure function;
//! its errors carry the JSON pointer of the field at fault (`details.path`, also at the head of
//! the message), or the line and column for a document that is not a template's shape.
//!
//! `video.encoder` is `"auto"` (absent) or `"software"` (6E Task 32, OD4): a class of encoder,
//! never a backend; the encoder choice (`export/choose.rs`) honours it.
//!
//! Field spellings follow the types (camelCase): `size` is `{"fixed": {"width", "height"}}` or
//! `"timeline"`; `rc` is `{"vbr": {"bps"}}` or `{"vbrPerPixel": {"bppMilli", "minBps",
//! "maxBps"}}`; `gop` is `{"secondsMilli", "closed"}`. Bits a pixel and GOP seconds are in
//! thousandths so the size and bitrate arithmetic stays integer (`export/fit.rs`).

#[cfg(feature = "testing")]
use std::sync::OnceLock;

use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{AudioCodec, VideoCodec};

/// The capability report's profile (one type in the generated TS): a template takes H.264
/// `high|main|baseline`, AV1 `main`, HEVC `main|main10`.
pub use crate::jobs::Profile;

/// A format template (spec §9.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatTemplate {
    /// `[a-z0-9][a-z0-9-]{0,63}`; a first-party name is bare, a pack's is addressed
    /// `@<pub>/<pack>:<name>` (Task 2b).
    pub name: String,
    /// ≥ 1.
    pub version: u32,
    /// 1–120 characters, no control characters.
    pub title: String,
    pub container: Container,
    pub video: VideoSpec,
    pub audio: AudioSpec,
    /// `null`: no gain, no limiter; the loudness is measured and reported. The key must be
    /// present ([`parse`] refuses a template without it), so a pack author cannot drop the
    /// loudness contract by omission.
    #[serde(default)]
    pub loudness: Option<LoudnessTarget>,
    /// A caption safe-zone name: a pack template's from the catalogue
    /// (`fin_core::captions::presets::safe_zones`), a first-party one a frozen v1 zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_zone: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Container {
    Mp4,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VideoSpec {
    /// Parsed: H.264, AV1, HEVC; produced: H.264 and AV1 (HEVC only with the codec plugin).
    pub codec: VideoCodec,
    pub profile: Profile,
    pub size: SizeRule,
    pub rc: RcRule,
    pub gop: GopRule,
    /// The encoder's speed preset where it has one (SVT-AV1: 0–13; `av1-web` runs at 8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<u8>,
    /// Which class of encoder may take the export (6E Task 32, OD4); absent is `auto`, and
    /// `auto` is left out when written so a template without it keeps its bytes.
    #[serde(default, skip_serializing_if = "EncoderChoice::is_auto")]
    pub encoder: EncoderChoice,
}

/// `auto`: a hardware encoder that passed this machine's quality check, else software;
/// `software`: software encoders only, for when the same encoder on every machine matters more
/// than speed. A class of capability, never a backend (Decision 2); output is still not
/// byte-identical across machines (Decision 14). A pack template that sets it needs host API 1.6.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum EncoderChoice {
    #[default]
    Auto,
    Software,
}

impl EncoderChoice {
    pub fn is_auto(&self) -> bool {
        *self == EncoderChoice::Auto
    }
}

/// The template frame: a fixed even size (64–8192 each way), or the timeline's resolution
/// rounded down to even (`export/fit.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum SizeRule {
    Fixed { width: u32, height: u32 },
    Timeline,
}

/// Rate control: a VBR target (100 kb/s – 400 Mb/s), or one from the output's pixels a second
/// (`bppMilli / 1000 × width × height × rate`) clamped to `[minBps, maxBps]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum RcRule {
    Vbr {
        bps: u32,
    },
    VbrPerPixel {
        #[serde(rename = "bppMilli")]
        bpp_milli: u32,
        #[serde(rename = "minBps")]
        min_bps: u32,
        #[serde(rename = "maxBps")]
        max_bps: u32,
    },
}

/// A keyframe every `secondsMilli / 1000` s (0.1–10 s); GOPs are always closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GopRule {
    pub seconds_milli: u32,
    pub closed: bool,
}

/// AAC-LC (32–320 kb/s) or Opus (6–510 kb/s), stereo at 48 kHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AudioSpec {
    pub codec: AudioCodec,
    pub bitrate: u32,
    pub channels: u16,
    pub rate: u32,
}

/// The integrated loudness target (−40…0 LUFS) and the true-peak ceiling (−9…0 dBTP); at least
/// one is given. Only a ceiling (the masters): no gain, the limiter runs only above it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LoudnessTarget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrated: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_peak: Option<f64>,
}

/// The kernel compiles in no template (P0 Task 9; fc §2.5): a template reaches a render through a
/// pack. What follows is for tests only (the `testing` feature, never in a shipped build): the
/// bundled `@finisher/formats` pack's own files (read by path, in the manifest's order) and
/// `test-av1-aac`.
#[cfg(feature = "testing")]
const PACK_JSON: &[&str] = &[
    include_str!("../../../../resources/plugins/bundled/formats/templates/social-9x16-1080p.json"),
    include_str!("../../../../resources/plugins/bundled/formats/templates/master-16x9-1080p.json"),
    include_str!("../../../../resources/plugins/bundled/formats/templates/master-16x9-2160p.json"),
    include_str!("../../../../resources/plugins/bundled/formats/templates/av1-web.json"),
];
/// Decision 4: AV1 + AAC-LC for the Linux AAC export tests; never shipped, never listed.
#[cfg(feature = "testing")]
const TESTING_JSON: &str = include_str!("templates/test-av1-aac.json");

/// The `@finisher/formats` pack's four templates as the pack ships them, in its manifest's order,
/// parsed once through [`parse_compiled`]. Tests only.
#[cfg(feature = "testing")]
pub fn pack_fixtures() -> &'static [FormatTemplate] {
    static ALL: OnceLock<Vec<FormatTemplate>> = OnceLock::new();
    ALL.get_or_init(|| PACK_JSON.iter().map(|j| compiled(j)).collect())
}

/// The pack's template `name`, or `test-av1-aac`. Tests only: the file `tests/export_templates.rs`
/// `pack_templates_parse_with_fin_media` reads is the one compiled in here.
#[cfg(feature = "testing")]
pub fn fixture(name: &str) -> Option<&'static FormatTemplate> {
    static T: OnceLock<FormatTemplate> = OnceLock::new();
    pack_fixtures()
        .iter()
        .find(|t| t.name == name)
        .or_else(|| Some(T.get_or_init(|| compiled(TESTING_JSON))).filter(|t| t.name == name))
}

#[cfg(feature = "testing")]
fn compiled(json: &str) -> FormatTemplate {
    match parse_compiled(json) {
        Ok(t) => t,
        // A file this crate compiles in for tests; `pack_templates_parse_with_fin_media` keeps this unreachable.
        Err(e) => panic!("a fixture template does not parse: {}", e.message),
    }
}

/// [`parse`] over raw bytes (a pack's file): UTF-8 first.
pub fn parse_bytes(bytes: &[u8]) -> Result<FormatTemplate, CoreError> {
    match std::str::from_utf8(bytes) {
        Ok(s) => parse(s),
        Err(e) => Err(invalid("", "utf8", format!("not UTF-8 ({e})"))),
    }
}

/// At most `MAX_ECHO` characters of untrusted text go into a message.
const MAX_ECHO: usize = 64;

/// `s` cut to [`MAX_ECHO`] characters (`…` when cut), for messages.
fn short(s: &str) -> String {
    let mut out: String = s.chars().take(MAX_ECHO).collect();
    if s.chars().nth(MAX_ECHO).is_some() {
        out.push('…');
    }
    out
}

fn shape(e: &serde_json::Error) -> CoreError {
    let text = e.to_string();
    let text: String = if text.chars().count() > 4 * MAX_ECHO {
        text.chars().take(4 * MAX_ECHO).chain(['…']).collect()
    } else {
        text
    };
    CoreError::new(
        "FORMAT_TEMPLATE_INVALID",
        format!("not a format template: {text}"),
    )
    .with_details(json!({
        "path": "",
        "reason": "shape",
        "line": e.line(),
        "column": e.column(),
    }))
}

/// The JSON pointer of the first array in `v`: no template field is an array, and serde's
/// derived structs would otherwise take a positional array for an object (`[1920, 1080]` for
/// `{width, height}`), a form the schema refuses and no pack may come to rely on.
fn first_array(v: &Value, at: &str) -> Option<String> {
    match v {
        Value::Array(_) => Some(if at.is_empty() { "/".into() } else { at.into() }),
        Value::Object(m) => m.iter().find_map(|(k, x)| {
            let k = k.replace('~', "~0").replace('/', "~1");
            first_array(x, &format!("{at}/{k}"))
        }),
        _ => None,
    }
}

/// The safe-zone names a template may name: a compiled-in one, the frozen v1 zones (arch D48:
/// what a name means forever, so a catalogue change cannot break first-party init); a pack's,
/// the catalogue's.
#[derive(Clone, Copy)]
enum Zones {
    Frozen,
    Catalogue,
}

/// [`parse`] of a compiled-in template (or a first-party one a job copied): its zone names
/// read the frozen table.
pub(crate) fn parse_compiled(json: &str) -> Result<FormatTemplate, CoreError> {
    parse_in(json, Zones::Frozen)
}

/// Parses and validates one template. Pure; the error names the field at fault.
pub fn parse(json: &str) -> Result<FormatTemplate, CoreError> {
    parse_in(json, Zones::Catalogue)
}

fn parse_in(json: &str, zones: Zones) -> Result<FormatTemplate, CoreError> {
    // Shape first, as a plain JSON value (serde_json's nesting limit bounds the walk): objects
    // only, and `loudness` written out.
    let raw: Value = serde_json::from_str(json).map_err(|e| shape(&e))?;
    if let Some(at) = first_array(&raw, "") {
        return Err(invalid(
            &at,
            "shape",
            "an array is not allowed here: write an object with named fields".into(),
        ));
    }
    // `video.encoder` checked on the value so a wrong one names its field (serde would only
    // say the document is not a template).
    if let Some(e) = raw.pointer("/video/encoder")
        && !matches!(e.as_str(), Some("auto" | "software"))
    {
        return Err(invalid(
            "/video/encoder",
            "encoder",
            format!(
                "{} is not an encoder choice: \"auto\" (or leave it out) or \"software\"",
                short(&e.to_string())
            ),
        ));
    }
    if raw.as_object().is_some_and(|o| !o.contains_key("loudness")) {
        return Err(invalid(
            "/loudness",
            "loudness",
            "required: an object, or null for no loudness processing".into(),
        ));
    }
    let t: FormatTemplate = serde_json::from_str(json).map_err(|e| shape(&e))?;
    validate(&t, zones).map_err(|e| {
        let mut e = e;
        if name_ok(&t.name)
            && let Value::Object(d) = &mut e.details
        {
            d.insert("template".into(), json!(t.name));
        }
        e
    })?;
    Ok(t)
}

/// `FORMAT_TEMPLATE_INVALID {path, reason}`: a field out of its bounds.
fn invalid(path: &str, reason: &str, message: String) -> CoreError {
    let at = if path.is_empty() { "template" } else { path };
    CoreError::new("FORMAT_TEMPLATE_INVALID", format!("{at}: {message}"))
        .with_details(json!({ "path": path, "reason": reason }))
}

/// `EXPORT_TEMPLATE_UNSUPPORTED {reason: codec}`: a codec no export produces.
fn unsupported_codec(path: &str, codec: Value, kind: &str) -> CoreError {
    CoreError::new(
        "EXPORT_TEMPLATE_UNSUPPORTED",
        format!("{path}: {kind} codec {codec} is not produced by an export"),
    )
    .with_details(json!({
        "path": path,
        "reason": "codec",
        "missing": [{ "codec": codec, "direction": "encode", "reason": "codec" }],
    }))
    .with_fix(match kind {
        "video" => "name H.264 or AV1 (for example the first-party `av1-web`); HEVC only with the codec plugin",
        _ => "name AAC-LC (`aac`) or Opus (`opus`)",
    })
}

/// The Unicode bidirectional controls (embeddings, overrides, isolates and the marks), which
/// would let a pack's title display as something else in `fin render --list-templates`.
fn bidi(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn name_ok(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn check(
    ok: bool,
    path: &str,
    reason: &str,
    message: impl FnOnce() -> String,
) -> Result<(), CoreError> {
    if ok {
        Ok(())
    } else {
        Err(invalid(path, reason, message()))
    }
}

const BPS: std::ops::RangeInclusive<u32> = 100_000..=400_000_000;

fn validate(t: &FormatTemplate, zones: Zones) -> Result<(), CoreError> {
    check(name_ok(&t.name), "/name", "name", || {
        format!(
            "{:?} is not a template name [a-z0-9][a-z0-9-]{{0,63}}",
            short(&t.name)
        )
    })?;
    check(t.version >= 1, "/version", "version", || {
        "must be at least 1".into()
    })?;
    let title_len = t.title.chars().count();
    check(
        (1..=120).contains(&title_len) && !t.title.chars().any(|c| c.is_control() || bidi(c)),
        "/title",
        "title",
        || "1–120 characters, no control or bidirectional-control characters".into(),
    )?;
    video(&t.video)?;
    audio(&t.audio)?;
    if let Some(l) = &t.loudness {
        loudness(l)?;
    }
    if let Some(zone) = &t.safe_zone {
        check(
            match zones {
                Zones::Frozen => fin_core::captions::frozen_v1::zone(zone).is_some(),
                Zones::Catalogue => fin_core::captions::presets::safe_zone(zone).is_some(),
            },
            "/safeZone",
            "safeZone",
            || format!("{:?} is not a safe-zone preset", short(zone)),
        )?;
    }
    Ok(())
}

fn video(v: &VideoSpec) -> Result<(), CoreError> {
    use Profile::*;
    let profiles: &[Profile] = match v.codec {
        VideoCodec::H264 => &[High, Main, Baseline],
        VideoCodec::Av1 => &[Main],
        VideoCodec::Hevc => &[Main, Main10],
        other => return Err(unsupported_codec("/video/codec", json!(other), "video")),
    };
    check(
        profiles.contains(&v.profile),
        "/video/profile",
        "profile",
        || {
            format!(
                "{:?} is not a profile of {:?} (one of {profiles:?})",
                v.profile, v.codec
            )
        },
    )?;
    if let SizeRule::Fixed { width, height } = v.size {
        for (field, n) in [("width", width), ("height", height)] {
            check(
                n % 2 == 0 && (64..=8192).contains(&n),
                &format!("/video/size/fixed/{field}"),
                "size",
                || format!("{n} is not an even size of 64–8192"),
            )?;
        }
    }
    let bps = |path: &str, n: u32| {
        check(BPS.contains(&n), path, "bitrate", || {
            format!("{n} b/s is outside 100 kb/s – 400 Mb/s")
        })
    };
    match v.rc {
        RcRule::Vbr { bps: n } => bps("/video/rc/vbr/bps", n)?,
        RcRule::VbrPerPixel {
            bpp_milli,
            min_bps,
            max_bps,
        } => {
            check(
                (1..=10_000).contains(&bpp_milli),
                "/video/rc/vbrPerPixel/bppMilli",
                "bitrate",
                || format!("{bpp_milli} thousandths of a bit a pixel is outside 1–10000"),
            )?;
            bps("/video/rc/vbrPerPixel/minBps", min_bps)?;
            bps("/video/rc/vbrPerPixel/maxBps", max_bps)?;
            check(
                min_bps <= max_bps,
                "/video/rc/vbrPerPixel/maxBps",
                "bitrate",
                || format!("maxBps {max_bps} is below minBps {min_bps}"),
            )?;
        }
    }
    check(
        (100..=10_000).contains(&v.gop.seconds_milli),
        "/video/gop/secondsMilli",
        "gop",
        || format!("{} ms is outside 0.1–10 s", v.gop.seconds_milli),
    )?;
    check(v.gop.closed, "/video/gop/closed", "gop", || {
        "GOPs are closed".into()
    })?;
    if let Some(p) = v.preset {
        check(p <= 13, "/video/preset", "preset", || {
            format!("{p} is outside 0–13")
        })?;
    }
    Ok(())
}

fn audio(a: &AudioSpec) -> Result<(), CoreError> {
    let (bounds, what) = match a.codec {
        AudioCodec::Aac => (32_000..=320_000, "AAC-LC: 32–320 kb/s"),
        AudioCodec::Opus => (6_000..=510_000, "Opus: 6–510 kb/s"),
        other => return Err(unsupported_codec("/audio/codec", json!(other), "audio")),
    };
    check(
        bounds.contains(&a.bitrate),
        "/audio/bitrate",
        "audioBitrate",
        || format!("{} b/s is outside {what}", a.bitrate),
    )?;
    check(a.channels == 2, "/audio/channels", "channels", || {
        format!("{} channels: exports are stereo", a.channels)
    })?;
    check(a.rate == 48_000, "/audio/rate", "rate", || {
        format!("{} Hz: exports are 48 kHz", a.rate)
    })
}

fn loudness(l: &LoudnessTarget) -> Result<(), CoreError> {
    check(
        l.integrated.is_some() || l.true_peak.is_some(),
        "/loudness",
        "loudness",
        || "give `integrated`, `truePeak` or both, or `null` for none".into(),
    )?;
    if let Some(i) = l.integrated {
        check(
            (-40.0..=0.0).contains(&i),
            "/loudness/integrated",
            "loudness",
            || format!("{i} LUFS is outside −40…0"),
        )?;
    }
    if let Some(p) = l.true_peak {
        check(
            (-9.0..=0.0).contains(&p),
            "/loudness/truePeak",
            "loudness",
            || format!("{p} dBTP is outside −9…0"),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use fin_core::captions::presets::{Catalogue, default_style, presets, with_catalogue};

    /// A compiled-in template names a frozen v1 zone, so a release whose catalogue drops that
    /// zone still loads it; a pack's template is checked against the catalogue.
    #[test]
    fn compiled_templates_read_the_frozen_zones() {
        let json = super::PACK_JSON[0];
        assert!(json.contains("\"safeZone\""));
        let empty = Catalogue {
            presets: presets().to_vec(),
            zones: Vec::new(),
            default: default_style(),
        };
        let (compiled, pack) =
            with_catalogue(empty, || (super::parse_compiled(json), super::parse(json)));
        assert!(compiled.is_ok(), "{compiled:?}");
        assert_eq!(pack.unwrap_err().details["reason"], "safeZone");
    }
}

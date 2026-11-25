//! Unit tests of `toolbox.rs`: cookie forms, tag orders and the output layout rule.

use super::*;

#[test]
fn cookie_forms() {
    let asc = [0x11, 0x90];
    let cookie = esds(&asc, 0, 0).split_off(4);
    assert_eq!(asc_of_cookie(&cookie).unwrap(), asc);
    assert_eq!(asc_of_cookie(&asc).unwrap(), asc);
    assert!(asc_of_cookie(&[0x03, 0x01]).is_none());
}

#[test]
fn tags_map_to_aac_orders() {
    use ChannelPos::*;
    assert_eq!(
        layout_of_tag(kAudioChannelLayoutTag_Stereo).unwrap().0,
        [L, R]
    );
    assert_eq!(
        layout_of_tag(kAudioChannelLayoutTag_MPEG_5_1_D).unwrap().0,
        [C, L, R, Ls, Rs, Lfe]
    );
    assert_eq!(
        layout_of_tag(kAudioChannelLayoutTag_AAC_7_1_B).unwrap().0,
        [C, L, R, Ls, Rs, Lb, Rb, Lfe]
    );
    assert_eq!(
        layout_of_tag(kAudioChannelLayoutTag_AAC_6_0)
            .unwrap()
            .channels(),
        6
    );
    assert!(layout_of_tag(0).is_none());
}

/// The converter's report decides: a tag without a rule, a layout of descriptions or no
/// report is mono/stereo by count, else `Unknown`; never another source's tag.
#[test]
fn output_layout_trusts_only_the_converter() {
    use ChannelPos::*;
    use objc2_core_audio_types::kAudioChannelLayoutTag_AAC_7_1_C;
    let report = |tag: u32, descriptions: u32| {
        let mut b = [tag, 0, descriptions].map(u32::to_ne_bytes).concat();
        b.resize(12 + 20 * descriptions.max(1) as usize, 0);
        b
    };
    let five_one = report(kAudioChannelLayoutTag_MPEG_5_1_D, 0);
    assert_eq!(output_layout(Some(&five_one), 6).0, [C, L, R, Ls, Rs, Lfe]);
    // A tag with a rule for another count, one without a rule (AAC_7_1_C's heights), a
    // layout of descriptions, a short report, none.
    let seven_one_c = report(kAudioChannelLayoutTag_AAC_7_1_C, 0);
    let described = report(0, 6);
    for r in [
        Some(&five_one[..]),
        Some(&seven_one_c[..]),
        Some(&described[..]),
        Some(&[1, 0][..]),
        None,
    ] {
        assert_eq!(output_layout(r, 8), ChannelLayout::unknown(8), "{r:?}");
        assert_eq!(output_layout(r, 2).0, [L, R], "{r:?}");
        assert_eq!(output_layout(r, 1).0, [C], "{r:?}");
    }
}

/// Three or more channels the converter does not report an order for are refused by the
/// decoder itself (#468, Fable judge 2026-11-25), naming what it reported: no report
/// (`outputLayout: null`) or the tag (0: channel descriptions). Mono, stereo and a ruled tag
/// of the right count are not refused.
#[test]
fn an_unreported_multichannel_order_is_refused_with_the_report() {
    use objc2_core_audio_types::kAudioChannelLayoutTag_AAC_7_1_C;
    use serde_json::Value;
    let report = |tag: u32| [tag, 0, 0].map(u32::to_ne_bytes).concat();
    let refusal = |r: Option<&[u8]>, n: usize| layout_refusal(r, &output_layout(r, n));
    let five_one = report(kAudioChannelLayoutTag_MPEG_5_1_D);
    assert!(refusal(Some(&five_one), 6).is_none());
    assert!(refusal(None, 1).is_none());
    assert!(refusal(None, 2).is_none());
    for (r, channels, said) in [
        (None, 6, Value::Null),
        (None, 8, Value::Null),
        (
            Some(report(kAudioChannelLayoutTag_AAC_7_1_C)),
            8,
            json!(kAudioChannelLayoutTag_AAC_7_1_C),
        ),
        (Some(report(0)), 6, json!(0)),
        (
            Some(five_one.clone()),
            8,
            json!(kAudioChannelLayoutTag_MPEG_5_1_D),
        ),
    ] {
        let e = refusal(r.as_deref(), channels).expect("refused");
        assert_eq!(e.code, "CODEC_UNAVAILABLE");
        let d = e.details;
        assert_eq!(d["reason"], "channels");
        assert_eq!(d["backend"], BACKEND.0);
        assert_eq!(d["channels"], channels);
        assert_eq!(d["outputLayout"], said, "{channels}");
    }
}

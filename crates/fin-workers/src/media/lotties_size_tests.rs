//! `lotties.rs`: the size-class gate of #238 (`size_gate`), decided before thorvg sees the
//! template.

use fin_media::jobs::TemplateSizeRefusal;

use super::*;

fn asset() -> ManifestAsset {
    ManifestAsset {
        asset: "a1".into(),
        kind: fin_core::AssetKind::LottieTemplate,
        fingerprint: "fp".into(),
        input: fin_media::jobs::InputName::asset("a1").unwrap(),
        proxies: Vec::new(),
    }
}

fn checked(side: u32, refused: Option<u32>) -> TemplateChecked {
    TemplateChecked {
        fingerprint: "fp".into(),
        blake3: "b3".into(),
        side,
        refused: refused.map(|side| TemplateSizeRefusal {
            side,
            reason: "memory".into(),
        }),
    }
}

fn gate(c: &TemplateChecked, w: u32, h: u32) -> Result<(), LayerIssue> {
    size_gate(&asset(), c, Size::new(w, h))
}

#[test]
fn raster_in_base_class_draws_with_base_pass() {
    assert!(gate(&checked(256, None), 256, 86).is_ok());
    assert!(gate(&checked(256, None), 1, 1).is_ok());
}

#[test]
fn larger_raster_skips_size_unchecked_with_class() {
    let e = gate(&checked(256, None), 644, 215).unwrap_err();
    assert_eq!(e.code, "TEMPLATE_UNCHECKED");
    assert_eq!(
        e.details,
        json!({ "reason": "sizeUnchecked", "side": 1024, "asset": "a1", "fingerprint": "fp", "retryable": true })
    );
    let e = gate(&checked(256, None), 4000, 8192).unwrap_err();
    assert_eq!(e.details["side"], 8192);
}

#[test]
fn listed_side_covers_smaller_classes() {
    let c = checked(4096, None);
    for side in [256, 1024, 2048, 4096] {
        assert!(gate(&c, side, 10).is_ok(), "{side}");
    }
    assert_eq!(gate(&c, 4097, 10).unwrap_err().details["side"], 8192);
}

#[test]
fn refused_side_skips_template_invalid_at_and_above() {
    let c = checked(256, Some(2048));
    for side in [2048, 4096, 8192] {
        let e = gate(&c, side, 10).unwrap_err();
        assert_eq!(e.code, "TEMPLATE_INVALID", "{side}");
        assert_eq!(
            e.details,
            json!({ "reason": "memory", "side": 2048, "asset": "a1", "fingerprint": "fp" })
        );
    }
}

#[test]
fn between_pass_and_refusal_is_size_unchecked() {
    let c = checked(1024, Some(8192));
    assert!(gate(&c, 1024, 10).is_ok());
    for (side, class) in [(2048, 2048), (3000, 4096)] {
        let e = gate(&c, side, 10).unwrap_err();
        assert_eq!(e.code, "TEMPLATE_UNCHECKED", "{side}");
        assert_eq!(e.details["side"], class, "{side}");
    }
    assert_eq!(gate(&c, 8192, 10).unwrap_err().code, "TEMPLATE_INVALID");
}

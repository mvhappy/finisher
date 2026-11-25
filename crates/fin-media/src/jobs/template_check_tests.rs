//! `template_check.rs`: the size classes of #238 and their rasters.

use proptest::prelude::*;

use super::*;
use crate::raster::ladder_size;

#[test]
fn class_of_maps_boundaries() {
    for (side, class) in [
        (1, 256),
        (256, 256),
        (257, 1024),
        (1024, 1024),
        (1025, 2048),
        (2048, 2048),
        (2049, 4096),
        (4097, 8192),
        (8192, 8192),
    ] {
        assert_eq!(template_size_class(Size::new(side, 1)), class, "{side}");
        assert_eq!(template_size_class(Size::new(1, side)), class, "{side}");
    }
}

#[test]
fn class_raster_keeps_the_aspect_on_the_longer_side() {
    assert_eq!(
        template_class_raster(Size::new(300, 100), 1024),
        Size::new(1024, 342)
    );
    assert_eq!(
        template_class_raster(Size::new(100, 300), 2048),
        Size::new(683, 2048)
    );
    assert_eq!(
        template_class_raster(Size::new(100_000, 1), 1024),
        Size::new(1024, 1)
    );
    // The largest class is drawn square: the ladder clamps each axis on its own.
    assert_eq!(
        template_class_raster(Size::new(1920, 1080), 8192),
        Size::new(8192, 8192)
    );
}

proptest! {
    /// Every raster a look may draw (the ladder size, each axis clamped to 8192) whose class is
    /// C fits inside the raster a check at C draws, axis by axis.
    #[test]
    fn class_raster_covers_every_ladder_size_in_class(
        w in 1u32..20_000,
        h in 1u32..20_000,
        scale in 0.001f64..400.0,
    ) {
        let intrinsic = Size::new(w, h);
        let size = ladder_size(intrinsic, scale, 8192);
        let class = template_size_class(size);
        prop_assume!(class > TEMPLATE_CHECK_SIDE);
        let r = template_class_raster(intrinsic, class);
        prop_assert!(size.width <= r.width && size.height <= r.height, "{size:?} in {r:?} at {class}");
    }
}

#[test]
fn checked_defaults_to_base_side() {
    let c: TemplateChecked = serde_json::from_str(r#"{"fingerprint":"fp","blake3":"b3"}"#).unwrap();
    assert_eq!(c.side, TEMPLATE_CHECK_SIDE);
    assert_eq!(c.refused, None);
    assert_eq!(c.covers(256), SizeCover::Checked);
    assert_eq!(c.covers(1024), SizeCover::Unchecked);
}

#[test]
fn coverage_is_monotone() {
    let c = TemplateChecked {
        fingerprint: "fp".into(),
        blake3: "b3".into(),
        side: 2048,
        refused: Some(TemplateSizeRefusal {
            side: 8192,
            reason: "memory".into(),
        }),
    };
    assert_eq!(c.covers(256), SizeCover::Checked);
    assert_eq!(c.covers(1024), SizeCover::Checked);
    assert_eq!(c.covers(2048), SizeCover::Checked);
    assert_eq!(c.covers(4096), SizeCover::Unchecked);
    let refused = c.refused.as_ref().unwrap();
    assert_eq!(c.covers(8192), SizeCover::Refused(refused));
}

#[test]
fn limits_follow_the_class() {
    const MIB: u64 = 1 << 20;
    let l = |side| template_size_limits(side).map(|l| (l.enforced, l.sampled, l.address_space));
    assert_eq!(l(1024), Some((512 * MIB, 1024 * MIB, 1024 * MIB)));
    assert_eq!(l(2048), Some((512 * MIB, 1024 * MIB, 1024 * MIB)));
    assert_eq!(l(4096), Some((1024 * MIB, 1536 * MIB, 2048 * MIB)));
    assert_eq!(l(8192), Some((2048 * MIB, 3072 * MIB, 4096 * MIB)));
    assert_eq!(l(256), None);
    assert_eq!(l(3000), None);
}

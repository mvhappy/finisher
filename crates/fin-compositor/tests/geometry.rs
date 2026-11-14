//! Geometry, coverage and mip levels against hand-computed values (spec §5.1).

mod common;

use fin_compositor::placement::place;
use fin_compositor::{
    Picture, SourceFrame, base_box, coverage, crop_quad, invert, layer_matrix, mip_level,
    transform_point,
};
use fin_core::eval::{PlanCrop, PlanTransform};
use fin_core::{BlendMode, Fit, Resolution};
use fin_media::{ColourTags, PixelFormat, Rotation, Size};

fn res(width: u32, height: u32) -> Resolution {
    Resolution { width, height }
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

#[test]
fn contain_fits_and_centres() {
    let b = base_box(Size::new(1920, 1080), res(1080, 1920), Fit::Contain);
    assert_eq!((b.x, b.y, b.width, b.height), (0.0, 656.25, 1080.0, 607.5));
    let b = base_box(Size::new(1080, 1920), res(1920, 1080), Fit::Contain);
    assert_eq!((b.x, b.y, b.width, b.height), (656.25, 0.0, 607.5, 1080.0));
    let b = base_box(Size::new(640, 360), res(1920, 1080), Fit::Contain);
    assert_eq!((b.x, b.y, b.width, b.height), (0.0, 0.0, 1920.0, 1080.0));
}

#[test]
fn the_default_transform_is_the_base_box() {
    let frame = res(1920, 1080);
    let b = base_box(Size::new(1080, 1920), frame, Fit::Contain);
    let m = layer_matrix(&PlanTransform::default(), b, frame, Rotation::R0);
    assert!(close(transform_point(&m, [0.0, 0.0]), [656.25, 0.0]));
    assert!(close(transform_point(&m, [1.0, 1.0]), [1263.75, 1080.0]));
}

#[test]
fn rotations_anchors_mirroring_and_crop() {
    let frame = res(200, 100);
    let b = base_box(Size::new(200, 100), frame, Fit::Contain);
    let t = PlanTransform::default();
    // The coded picture of a 90° source (100×200 coded, 200×100 shown... here square for
    // clarity): coded (0, 0) shows at the display's top-right.
    let m = layer_matrix(&t, b, frame, Rotation::R90);
    assert!(close(transform_point(&m, [0.0, 0.0]), [200.0, 0.0]));
    assert!(close(transform_point(&m, [0.0, 1.0]), [0.0, 0.0]));
    let m = layer_matrix(&t, b, frame, Rotation::R180);
    assert!(close(transform_point(&m, [0.0, 0.0]), [200.0, 100.0]));
    let m = layer_matrix(&t, b, frame, Rotation::R270);
    assert!(close(transform_point(&m, [0.0, 0.0]), [0.0, 100.0]));
    // Anchor at the top-left corner: that corner lands at the frame centre plus position.
    let corner = PlanTransform {
        anchor: [0.0, 0.0],
        position: [10.0, -5.0],
        ..t
    };
    let m = layer_matrix(&corner, b, frame, Rotation::R0);
    assert!(close(transform_point(&m, [0.0, 0.0]), [110.0, 45.0]));
    assert!(close(transform_point(&m, [1.0, 1.0]), [310.0, 145.0]));
    // Rotation is clockwise about the anchor: 90° sends the item's right edge down.
    let rot = PlanTransform {
        rotation: 90.0,
        ..t
    };
    let m = layer_matrix(&rot, b, frame, Rotation::R0);
    assert!(close(transform_point(&m, [1.0, 0.5]), [100.0, 150.0]));
    // A negative scale mirrors about the anchor.
    let mirror = PlanTransform {
        scale: [-1.0, 1.0],
        ..t
    };
    let m = layer_matrix(&mirror, b, frame, Rotation::R0);
    assert!(close(transform_point(&m, [0.0, 0.0]), [200.0, 0.0]));
    // Crop cuts fractions of the base box from each side without moving the rest.
    let crop = PlanCrop {
        left: 0.25,
        right: 0.0,
        top: 0.1,
        bottom: 0.5,
    };
    let q = crop_quad(&t, b, frame, &crop).unwrap();
    assert!(close(q[0], [50.0, 10.0]) && close(q[2], [200.0, 50.0]));
    assert!(
        crop_quad(
            &t,
            b,
            frame,
            &PlanCrop {
                left: 0.6,
                right: 0.4,
                ..crop
            }
        )
        .is_none()
    );
    // The inverse undoes the matrix; a zero scale has none.
    let inv = invert(&layer_matrix(&rot, b, frame, Rotation::R90)).unwrap();
    let m = layer_matrix(&rot, b, frame, Rotation::R90);
    assert!(close(
        transform_point(&inv, transform_point(&m, [0.3, 0.7])),
        [0.3, 0.7]
    ));
    assert!(
        invert(&layer_matrix(
            &PlanTransform {
                scale: [0.0, 1.0],
                ..t
            },
            b,
            frame,
            Rotation::R0
        ))
        .is_none()
    );
}

#[test]
fn coverage_on_axis_aligned_half_pixel_and_rotated_edges() {
    let sq = [[10.0, 10.0], [20.0, 10.0], [20.0, 20.0], [10.0, 20.0]];
    assert_eq!(coverage(&sq, [15.0, 15.0]), 1.0);
    assert_eq!(coverage(&sq, [10.0, 15.0]), 0.5, "centre on the edge");
    assert_eq!(coverage(&sq, [9.5, 15.0]), 0.0);
    assert_eq!(coverage(&sq, [10.0, 10.0]), 0.25, "a corner");
    // The other winding gives the same.
    let rev = [sq[3], sq[2], sq[1], sq[0]];
    assert_eq!(coverage(&rev, [10.0, 15.0]), 0.5);
    // An edge at a half pixel: x = 10.25 seen from the centre 10.5 is d = 0.25 inside.
    let half = [[10.25, 0.0], [30.0, 0.0], [30.0, 30.0], [10.25, 30.0]];
    assert_eq!(coverage(&half, [10.5, 15.0]), 0.75);
    // A big square rotated 30° about (50, 50): its left edge passes through the rotated
    // point; a pixel 0.2 px inside along the inward normal has coverage 0.7.
    let (s, c) = (libm::sin(30f64.to_radians()), libm::cos(30f64.to_radians()));
    let rot = |x: f64, y: f64| {
        [
            50.0 + (x - 50.0) * c - (y - 50.0) * s,
            50.0 + (x - 50.0) * s + (y - 50.0) * c,
        ]
    };
    let q = [
        rot(10.0, 10.0),
        rot(90.0, 10.0),
        rot(90.0, 90.0),
        rot(10.0, 90.0),
    ];
    let on_edge = rot(10.0, 50.0);
    let inside = [on_edge[0] + 0.2 * c, on_edge[1] + 0.2 * s];
    assert!((coverage(&q, inside) - 0.7).abs() < 1e-12);
    assert!((coverage(&q, on_edge) - 0.5).abs() < 1e-12);
    // A degenerate quad covers nothing.
    assert_eq!(
        coverage(
            &[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0], [3.0, 3.0]],
            [1.0, 1.0]
        ),
        0.0
    );
}

#[test]
fn mip_levels() {
    let src = Size::new(100, 100);
    for (s, want) in [
        (2.0, 0.0),
        (1.0, 0.0),
        (0.7, 0.514_573_172_829_758_3),
        (0.5, 1.0),
        (0.25, 2.0),
        (0.3, 1.736_965_594_166_206_3),
    ] {
        let m = [s * 100.0, 0.0, 0.0, 0.0, s * 100.0, 0.0, 0.0, 0.0, 1.0];
        assert!(
            (mip_level(&m, src) - want).abs() < 1e-12,
            "scale {s}: {}",
            mip_level(&m, src)
        );
    }
    // The smaller axis decides; rotation does not change it.
    let m = [100.0, 0.0, 0.0, 0.0, 25.0, 0.0, 0.0, 0.0, 1.0];
    assert_eq!(mip_level(&m, src), 2.0);
    let (s, c) = (0.5f64.sqrt(), 0.5f64.sqrt());
    let m = [
        c * 50.0,
        -s * 50.0,
        0.0,
        s * 50.0,
        c * 50.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    assert!((mip_level(&m, src) - 1.0).abs() < 1e-12);
}

/// Plan 6D Task 8: `contain` is the 4C base box (the fit-less call sites' value).
#[test]
fn contain_unchanged() {
    let b = base_box(Size::new(1920, 1080), res(1080, 1920), Fit::Contain);
    assert_eq!((b.x, b.y, b.width, b.height), (0.0, 656.25, 1080.0, 607.5));
}

/// A 4:3 source in a 9:16 frame covers it: scaled by the larger factor, centred, so the box
/// overflows the frame left and right and its short side equals the frame's.
#[test]
fn cover_fills_frame() {
    let b = base_box(Size::new(640, 480), res(1080, 1920), Fit::Cover);
    assert_eq!((b.x, b.y, b.width, b.height), (-740.0, 0.0, 2560.0, 1920.0));
    // The box contains the frame; the same source contained leaves bars instead.
    assert!(b.x <= 0.0 && b.x + b.width >= 1080.0 && b.y <= 0.0 && b.y + b.height >= 1920.0);
    // A source already of the frame's aspect covers and contains alike.
    let same = base_box(Size::new(540, 960), res(1080, 1920), Fit::Cover);
    assert_eq!(
        (same.x, same.y, same.width, same.height),
        (0.0, 0.0, 1080.0, 1920.0)
    );
    // The default transform puts the cover box where it is.
    let frame = res(1080, 1920);
    let m = layer_matrix(&PlanTransform::default(), b, frame, Rotation::R0);
    assert!(close(transform_point(&m, [0.0, 0.0]), [-740.0, 0.0]));
    assert!(close(transform_point(&m, [1.0, 1.0]), [1820.0, 1920.0]));
}

/// `none`: one display pixel per frame pixel, centred, whatever the frame.
#[test]
fn none_is_one_to_one() {
    let b = base_box(Size::new(640, 480), res(1080, 1920), Fit::None);
    assert_eq!((b.x, b.y, b.width, b.height), (220.0, 720.0, 640.0, 480.0));
    let b = base_box(Size::new(2000, 1000), res(1000, 500), Fit::None);
    assert_eq!(
        (b.x, b.y, b.width, b.height),
        (-500.0, -250.0, 2000.0, 1000.0)
    );
}

/// Crop fractions are fractions of the fitted box: cropping a quarter off the left of a cover
/// box removes a quarter of the box's width, not of the source's or the frame's.
#[test]
fn crop_fractions_of_fitted_box() {
    let frame = res(1080, 1920);
    let b = base_box(Size::new(640, 480), frame, Fit::Cover);
    let crop = PlanCrop {
        left: 0.25,
        right: 0.0,
        top: 0.5,
        bottom: 0.0,
    };
    let q = crop_quad(&PlanTransform::default(), b, frame, &crop).unwrap();
    assert!(close(q[0], [-740.0 + 640.0, 960.0]));
    assert!(close(q[2], [1820.0, 1920.0]));
}

/// A 90° source coded 1080 × 1920 shows 1920 × 1080, so `cover` in a 1920 × 1080 frame is the
/// frame exactly (fitted from the display size: the coded size would overflow it vertically),
/// and the coded picture's corners land rotated: coded (0, 0) at the frame's top-right.
#[test]
fn cover_of_a_rotated_source() {
    let frame = res(1920, 1080);
    let display = fin_media::display_size(
        Size::new(1080, 1920),
        Rotation::R90,
        fin_core::Rational::from_int(1),
    );
    assert_eq!(display, Size::new(1920, 1080));
    let b = base_box(display, frame, Fit::Cover);
    assert_eq!((b.x, b.y, b.width, b.height), (0.0, 0.0, 1920.0, 1080.0));
    let m = layer_matrix(&PlanTransform::default(), b, frame, Rotation::R90);
    assert!(close(transform_point(&m, [0.0, 0.0]), [1920.0, 0.0]));
    assert!(close(transform_point(&m, [0.0, 1.0]), [0.0, 0.0]));
    assert!(close(transform_point(&m, [1.0, 1.0]), [0.0, 1080.0]));
    assert!(close(transform_point(&m, [1.0, 0.0]), [1920.0, 1080.0]));
}

/// A decoded frame of `size` (coded) whose display size is `display` (`None`: its own).
fn frame_of(size: Size, display: Option<Size>) -> SourceFrame<'static> {
    SourceFrame {
        format: PixelFormat::I420,
        size,
        planes: [&[], &[], &[]],
        strides: [0, 0, 0],
        colour: ColourTags::BT709,
        hdr: None,
        rotation: Rotation::R0,
        pixel_aspect: fin_core::Rational::from_int(1),
        display,
    }
}

/// A `1080` proxy of a 3840 × 2160 original decodes at 1920 × 1080 but carries the original's
/// display size: under every `fit`, and with a crop, it lands exactly where the original does
/// (`none` at 3840 × 2160 frame pixels, not 1920 × 1080). Only the sampling level follows the
/// decoded size: one level finer for the half-size picture.
#[test]
fn a_proxy_lands_where_its_original_does() {
    let frame = res(1920, 1080);
    let out = Size::new(1920, 1080);
    let uhd = Size::new(3840, 2160);
    let original = Picture::Yuv(frame_of(uhd, None));
    let proxy = Picture::Yuv(frame_of(Size::new(1920, 1080), Some(uhd)));
    assert_eq!(proxy.display(), uhd);
    assert_eq!(proxy.size(), Size::new(1920, 1080));
    for fit in [Fit::Contain, Fit::Cover, Fit::None] {
        for crop in [0.0, 0.25] {
            let mut l =
                common::pictures::image_layer("c1", "a1", BlendMode::Normal, 1.0, 0.5, [0.0, 0.0]);
            l.fit = fit;
            l.crop.left = crop;
            let at =
                |p: &Picture| place(&l, p.size(), p.display(), p.rotation(), frame, out).unwrap();
            let (a, b) = (at(&original), at(&proxy));
            assert_eq!(a.quad, b.quad, "{fit:?} crop {crop}");
            assert_eq!(a.bounds, b.bounds, "{fit:?} crop {crop}");
            assert!(
                (a.level - b.level - 1.0).abs() < 1e-9,
                "{fit:?}: {} {}",
                a.level,
                b.level
            );
        }
        if fit == Fit::None {
            let mut l =
                common::pictures::image_layer("c1", "a1", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
            l.fit = fit;
            let p = place(
                &l,
                proxy.size(),
                proxy.display(),
                proxy.rotation(),
                frame,
                out,
            )
            .unwrap();
            assert!(close(p.quad[0], [-960.0, -540.0]), "{:?}", p.quad);
            assert!(close(p.quad[2], [2880.0, 1620.0]), "{:?}", p.quad);
        }
    }
}

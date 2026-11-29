//! The raster pass's unit tests (moved out of `raster.rs`, which is near its size cap).

use super::*;

/// The outline points of `ch` in `font` from `scaler`.
fn points(scaler: &mut Scaler<'_>, font: FontRef<'_>, ch: char) -> Vec<(f32, f32)> {
    let gid = font.charmap().map(ch);
    let outline = scaler.scale_outline(gid).expect("an outline");
    outline.points().iter().map(|p| (p.x, p.y)).collect()
}

/// One `ScaleContext` serves every face of a block: a face scaled after another must not
/// inherit its variation coordinates. `TestVar` has `wght` only; Inter has `opsz` then
/// `wght`, so a stale first coordinate would move Inter's optical size.
#[test]
fn faces_do_not_inherit_variation_coords() {
    let Some(dir) = std::env::var_os("FIN_FONT_CACHE") else {
        assert!(
            std::env::var("FIN_REQUIRE_FONTS").as_deref() != Ok("1"),
            "no font cache"
        );
        eprintln!("skipped: FIN_FONT_CACHE is not set");
        return;
    };
    let inter = std::fs::read(
        std::path::Path::new(&dir)
            .join("4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf"),
    )
    .expect("Inter Variable is in the cache");
    let var = fin_testfonts::test_variable();
    let inter_ref = FontRef::from_index(&inter, 0).unwrap();
    let var_ref = FontRef::from_index(&var, 0).unwrap();
    let mut fresh = ScaleContext::new();
    let want = points(
        &mut scaler(&mut fresh, inter_ref, 64.0, 400),
        inter_ref,
        'H',
    );
    let mut shared = ScaleContext::new();
    let _ = points(&mut scaler(&mut shared, var_ref, 64.0, 900), var_ref, 'H');
    let got = points(
        &mut scaler(&mut shared, inter_ref, 64.0, 400),
        inter_ref,
        'H',
    );
    assert_eq!(got, want, "Inter after TestVar at wght 900");
}

/// Every mask the raster draws lies inside the box planned for it (so the limits hold for
/// what is drawn): a slanted, heavily stroked "AV" of Noto Sans (stroke 50, scale 4: round
/// joins whose arcs zeno bounds by their control points) and a background box.
#[test]
fn masks_lie_inside_their_planned_boxes() {
    use fin_core::eval::{CaptionPaint, PaintBox, PaintStroke, WordPlan};
    use fin_core::layout::{Align, FaceRef, Measured, TextMeasurer, TextRequest, TextStyle};
    use fin_core::time::Rational;
    use sha2::{Digest, Sha256};

    struct Bytes(String, Arc<[u8]>);
    impl FontBytes for Bytes {
        fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
            (sha256 == self.0).then(|| self.1.clone())
        }
    }
    let sha = "f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8";
    let Some(dir) = std::env::var_os("FIN_FONT_CACHE") else {
        assert!(
            std::env::var("FIN_REQUIRE_FONTS").as_deref() != Ok("1"),
            "no font cache"
        );
        eprintln!("skipped: FIN_FONT_CACHE is not set");
        return;
    };
    let data = std::fs::read(std::path::Path::new(&dir).join(sha)).expect("Noto Sans");
    let hex: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(hex, sha);
    let fonts = Arc::new(Bytes(sha.into(), data.into()));
    let req = TextRequest {
        words: vec!["AV".into(), "VA".into()],
        style: TextStyle {
            family: "Noto Sans".into(),
            weight: 400,
            italic: false,
            size: 48.0,
            line_height: 1.25,
            letter_spacing: 0.0,
            align: Align::Left,
        },
        faces: vec![FaceRef {
            sha256: sha.into(),
            face: 0,
            family: "Noto Sans".into(),
            weight: 400,
            italic: false,
        }],
        max_width: None,
        max_lines: None,
    };
    let m = fin_text::Measurer::new(fonts.clone());
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("Noto Sans is here")
    };
    let shaped = crate::shaped_text(m.shape(&req).unwrap()).unwrap();
    let t = |n| Rational::new(n, 2).unwrap();
    let caption = CaptionPlan {
        words: vec![
            WordPlan::still("AV".into(), t(0), t(1), false),
            WordPlan::still("VA".into(), t(1), t(2), false),
        ],
        style: "default".into(),
        paint: CaptionPaint {
            color: [1.0, 1.0, 1.0, 1.0],
            stroke: Some(PaintStroke {
                color: [0.0, 0.0, 0.0, 1.0],
                width: 50.0,
            }),
            background: Some(PaintBox {
                color: [0.0, 0.0, 0.0, 0.5],
                padding: 7.3,
                radius: 9.1,
            }),
            highlight: None,
            origin: [100.37, 200.61],
        },
        layout: Some(layout),
        unmeasured: None,
    };
    let bytes = font_bytes(&shaped, fonts.as_ref()).unwrap();
    let p = crate::compose::prepare(
        &caption,
        &shaped,
        &bytes,
        (4.0, crate::Scaled::Quads),
        crate::MAX_RASTER_PIXELS,
    )
    .unwrap();
    let mut scratch = Scratch::new();
    // The drawing order of `place` and `line_boxes`: boxes, then per glyph stroke, fill.
    let mut drawn = Vec::new();
    for (_, r) in &p.rects {
        drawn.push(("box", crate::boxes::render(r, &mut scratch)));
    }
    for w in &p.words {
        let style = Style::Stroke(stroke::style(w.stroke));
        for o in &w.outlines {
            drawn.push(("stroke", Mask::render(o.path(), style, &mut scratch)));
            drawn.push((
                "fill",
                Mask::render(o.path(), Style::Fill(Fill::NonZero), &mut scratch),
            ));
        }
    }
    assert_eq!(drawn.len(), p.plan.boxes.len());
    for ((what, m), [l, t, r, b]) in drawn.iter().zip(&p.plan.boxes) {
        let got = [m.left, m.top, m.right(), m.bottom()].map(f64::from);
        assert!(
            got[0] >= *l && got[1] >= *t && got[2] <= *r && got[3] <= *b,
            "{what} mask {got:?} outside its planned box {:?}",
            [l, t, r, b]
        );
    }
}

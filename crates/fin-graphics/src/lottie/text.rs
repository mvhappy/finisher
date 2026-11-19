//! A text slot's document and how its text is laid out and placed (6D Decision 16): the
//! request `fin-text` measures and shapes, the caption plan `fin-captions` draws from it, and
//! where the raster's top-left goes in the text layer's space. Pure.
//!
//! **The document** (Lottie's text document, the slot's first keyframe): `t` the text, `f`
//! the font's `fName`, `s` the size, `fc` the fill (0…1, or 0…255 from old exporters), `j`
//! the justification (0 left, 1 right, 2 centre; the justified variants read as left), `lh`
//! the line height and `tr` the tracking (1/1000 em), `sz`/`ps` a box's size and top-left
//! (box text), `sc`/`sw` a stroke. Words are the text split at white space: a line break in
//! the text is a space (`fin-text` lays out one paragraph, wrapped to the box's width).
//!
//! **Fonts.** The family is the `fonts.list` entry's `fFamily` for the document's `fName`,
//! its weight and slope read from `fStyle`; the face is the project's pin of that family (that
//! weight and slope, else the nearest weight), then every fallback pin whose scripts meet the
//! text's, as captions choose them. A family the project does not pin is `FONT_UNPINNED`:
//! never a system or other face.

use fin_core::eval::{CaptionPaint, CaptionPlan, PaintStroke, WordPlan};
use fin_core::layout::{Align, FaceRef, TextLayout, TextRequest, TextStyle, scripts_of_text};
use fin_core::{CoreError, FontPin, Fonts, Rational, font_key};
use serde_json::{Value, json};

use super::prepare::TemplateFont;

/// Horizontal justification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Justify {
    Left,
    Right,
    Center,
}

/// A text slot's document.
#[derive(Debug, Clone, PartialEq)]
pub struct TextDoc {
    pub text: String,
    /// The `fName` of a `fonts.list` entry.
    pub font: String,
    pub size: f64,
    pub fill: [f64; 3],
    pub justify: Justify,
    /// Line height in px (`None`: 1.2 em).
    pub line_height: Option<f64>,
    /// Tracking in 1/1000 em.
    pub tracking: f64,
    /// Box text: its size and top-left, in the layer's space.
    pub box_size: Option<[f64; 2]>,
    pub box_pos: Option<[f64; 2]>,
    /// Stroke colour and width.
    pub stroke: Option<([f64; 3], f64)>,
}

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn pair(v: &Value, k: &str) -> Option<[f64; 2]> {
    let a = v.get(k)?.as_array()?;
    let x = a.first()?.as_f64()?;
    let y = a.get(1)?.as_f64()?;
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

fn colour(v: &Value, k: &str) -> Option<[f64; 3]> {
    let a = v.get(k)?.as_array()?;
    let mut c = [0.0; 3];
    for (i, out) in c.iter_mut().enumerate() {
        *out = a.get(i)?.as_f64().filter(|n| n.is_finite())?;
    }
    let scale = if c.iter().any(|&x| x > 1.0) {
        255.0
    } else {
        1.0
    };
    Some(c.map(|x| (x / scale).clamp(0.0, 1.0)))
}

impl TextDoc {
    /// The document's fields, with Lottie's defaults for those it leaves out.
    pub fn from_json(d: &Value) -> TextDoc {
        TextDoc {
            text: d.get("t").and_then(Value::as_str).unwrap_or("").to_string(),
            font: d.get("f").and_then(Value::as_str).unwrap_or("").to_string(),
            size: num(d, "s").unwrap_or(10.0),
            fill: colour(d, "fc").unwrap_or([0.0; 3]),
            justify: match num(d, "j") {
                Some(1.0) => Justify::Right,
                Some(2.0) => Justify::Center,
                _ => Justify::Left,
            },
            line_height: num(d, "lh").filter(|&l| l > 0.0),
            tracking: num(d, "tr").unwrap_or(0.0),
            box_size: pair(d, "sz"),
            box_pos: pair(d, "ps"),
            stroke: colour(d, "sc")
                .zip(num(d, "sw").filter(|&w| w > 0.0))
                .filter(|_| d.get("sc").is_some()),
        }
    }

    /// The words of `text` (the plan's, else the document's own).
    pub fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }
}

/// `(weight, italic)` of a font style name ("Bold Italic", "SemiBold", …).
fn weight_of(style: &str) -> (u16, bool) {
    let s = style.to_ascii_lowercase().replace([' ', '-', '_'], "");
    let italic = s.contains("italic") || s.contains("oblique");
    let weight = [
        ("extralight", 200),
        ("ultralight", 200),
        ("semibold", 600),
        ("demibold", 600),
        ("extrabold", 800),
        ("ultrabold", 800),
        ("thin", 100),
        ("light", 300),
        ("medium", 500),
        ("bold", 700),
        ("black", 900),
        ("heavy", 900),
    ]
    .iter()
    .find(|(k, _)| s.contains(k))
    .map_or(400, |&(_, w)| w);
    (weight, italic)
}

fn face_ref(pin: &FontPin) -> FaceRef {
    FaceRef {
        sha256: pin.sha256.clone(),
        face: pin.face,
        family: pin.family.clone(),
        weight: pin.weight,
        italic: pin.italic,
    }
}

/// `FONT_UNPINNED {families}`: families a template names that the project does not pin.
pub fn unpinned(families: Vec<String>) -> CoreError {
    let fix = families
        .first()
        .map(|f| format!("fin fonts pin \"{f}\""))
        .unwrap_or_default();
    CoreError::new(
        "FONT_UNPINNED",
        format!(
            "the template names font families the project does not pin: {}",
            families.join(", ")
        ),
    )
    .with_details(json!({ "families": families }))
    .with_fix(fix)
}

/// Every family `fonts` names has a pin in `pins` (`FONT_UNPINNED` lists those that do not).
pub fn check_fonts(fonts: &[TemplateFont], pins: &Fonts) -> Result<(), CoreError> {
    let mut missing: Vec<String> = Vec::new();
    for f in fonts {
        let family = if f.family.is_empty() {
            &f.name
        } else {
            &f.family
        };
        let pinned = pins.pins.values().any(|p| p.family == *family);
        if !pinned && !missing.contains(family) {
            missing.push(family.clone());
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(unpinned(missing))
    }
}

/// The request `fin-text` lays `words` out with for `doc` (`FONT_UNPINNED` when its family has
/// no pin).
pub fn text_request(
    doc: &TextDoc,
    words: Vec<String>,
    fonts: &[TemplateFont],
    pins: &Fonts,
) -> Result<TextRequest, CoreError> {
    let named = fonts.iter().find(|f| f.name == doc.font);
    let family = named
        .map(|f| f.family.clone())
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| doc.font.clone());
    let (weight, italic) = weight_of(named.map_or("", |f| f.style.as_str()));
    let exact = pins.pins.get(&font_key(&family, weight, italic));
    let nearest = || {
        pins.pins
            .values()
            .filter(|p| p.family == family)
            .min_by_key(|p| (p.italic != italic, p.weight.abs_diff(weight)))
    };
    let pin = exact
        .or_else(nearest)
        .ok_or_else(|| unpinned(vec![family.clone()]))?;
    let scripts = scripts_of_text(&words.join(" "));
    let mut faces = vec![face_ref(pin)];
    for k in &pins.fallback {
        if let Some(p) = pins.pins.get(k)
            && p.sha256 != pin.sha256
            && p.scripts.iter().any(|s| scripts.contains(s))
        {
            faces.push(face_ref(p));
        }
    }
    let size = doc.size.clamp(0.25, 4096.0);
    Ok(TextRequest {
        words,
        style: TextStyle {
            family: pin.family.clone(),
            weight: pin.weight,
            italic: pin.italic,
            size,
            line_height: doc.line_height.map_or(1.2, |l| l / size).clamp(0.25, 16.0),
            letter_spacing: (doc.tracking / 1000.0).clamp(-0.5, 4.0),
            align: match doc.justify {
                Justify::Left => Align::Left,
                Justify::Right => Align::Right,
                Justify::Center => Align::Center,
            },
        },
        faces,
        max_width: doc.box_size.map(|s| s[0].clamp(0.0, 1_000_000.0)),
        max_lines: None,
    })
}

/// The caption plan `fin-captions` draws a text slot from: `words` unanimated, the document's
/// fill and stroke, the layout's top-left at the origin.
pub fn caption_plan(doc: &TextDoc, words: &[String], layout: TextLayout) -> CaptionPlan {
    let one = Rational::from_int(1);
    CaptionPlan {
        words: words
            .iter()
            .map(|w| WordPlan::still(w.clone(), Rational::zero(), one, false))
            .collect(),
        style: "lottie".into(),
        paint: CaptionPaint {
            color: [doc.fill[0], doc.fill[1], doc.fill[2], 1.0],
            stroke: doc.stroke.map(|(c, width)| PaintStroke {
                color: [c[0], c[1], c[2], 1.0],
                width,
            }),
            background: None,
            highlight: None,
            origin: [0.0, 0.0],
        },
        layout: Some(layout),
        unmeasured: None,
    }
}

/// Where the layout's top-left lies in the text layer's space: a box's top-left for box text;
/// for point text, the first line's baseline at the layer origin, the lines' left edge, centre
/// or right edge (by the justification) there too.
pub fn layout_origin(doc: &TextDoc, layout: &TextLayout) -> [f64; 2] {
    if doc.box_size.is_some() {
        return doc.box_pos.unwrap_or([0.0, 0.0]);
    }
    let width = f64::from(layout.width) / 64.0;
    let baseline = layout
        .lines
        .first()
        .map_or(0.0, |l| f64::from(l.baseline) / 64.0);
    let x = match doc.justify {
        Justify::Left => 0.0,
        Justify::Center => -width / 2.0,
        Justify::Right => -width,
    };
    [x, -baseline]
}

//! A template made ready for thorvg (6D Decision 16): what it declares (its slots by id and
//! kind, its fonts), and **its text slots taken out of thorvg's hands**. thorvg's text engine
//! is never used (arch §27.10: no shaping, bidi or fallback), so each text layer whose
//! document is a text slot (`t.d.sid`) becomes:
//!
//! - a **null layer** with the text layer's `ind`, parent, transform, timing and blend kept
//!   (so its children and its animation stay as they were), and its text removed;
//! - directly below it in the stack (the null draws nothing, so the order is the text's), an
//!   **image layer** parented to it, with the text layer's opacity, of the image asset
//!   `fin-text:<slot>`. The worker draws the slot's text with `fin-captions`, and
//!   [`Prepared::instantiate`] writes that raster into the asset and the layer's position and
//!   scale, so the raster's top-left lands where the layout's does in the text layer's space,
//!   at its oversampled scale. These are written into the JSON (markers `prepare` leaves), not
//!   set as slots: the image's size, place and scale follow its text together, and one
//!   load holds one text's image (a new text is a new load).
//!
//! The text slot's own entry leaves `slots` (a text document applied to an image would be the
//! wrong kind). Text layers that are no slot are left to thorvg (glyphs baked in `chars` draw;
//! fonts alone draw nothing, as no font loader is compiled). A text layer used as a track
//! matte (`td`) keeps that role on the null, which draws nothing, so its matte is empty.
//!
//! **Default image slots** leave `slots` too: thorvg 1.1.3 crashes at load applying one (a
//! `slots` entry naming an asset; found by this task's tests), while an image slot set later
//! (`set_slots`) draws. A default is an image's when its `p.p` is a string, whatever its `w`
//! and `h` say: thorvg parses an image slot's value as an asset and reads what it parsed as an
//! image, so an audio asset there (`data:audio/…`, or a file without `w` and `h`) is read as one
//! too. Every such default leaves; the assets keep their own pictures, so nothing drawn
//! changes. Without text slots this is a splice of the `slots` text, not a parse of the
//! template. **Image slots** are those defaults' ids and every asset's `sid` (read without a
//! tree of the assets). **Bound slots** are those some `sid` under `layers` or `assets` names
//! (`sids.rs`, read as a stream).
//!
//! **Memory.** Only a template with text slots is parsed whole (a JSON tree is ~16 times the
//! text), and only up to [`REWRITE_LIMIT`]; otherwise only `slots` and `fonts` are read, each
//! up to [`TREE_LIMIT`], the rest skipped as it is read.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use fin_core::CoreError;

use super::slots::{SlotImage, TextImage, png_data_url};
use super::text::TextDoc;

/// The largest template whose text slots are rewritten (a tree of ~128 MiB at most).
pub const REWRITE_LIMIT: usize = 8 * 1024 * 1024;
/// The longest `slots` or `fonts` text read into a tree.
pub const TREE_LIMIT: usize = 1024 * 1024;

/// One `fonts.list` entry: the name text documents use (`fName`), its family and style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateFont {
    pub name: String,
    pub family: String,
    pub style: String,
}

/// A text slot and its document (the template's default text and style).
#[derive(Debug, Clone, PartialEq)]
pub struct TextSlot {
    pub id: String,
    pub doc: TextDoc,
}

/// A template ready to load: `json` (rewritten when it has text or default image slots, else
/// `None`: load the original bytes), its frame rate `fr` and size `w` × `h`, the ids of the slots thorvg takes
/// (the template's own but its text slots), the text slots, and the fonts it names.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub json: Option<Vec<u8>>,
    pub fr: Option<f64>,
    pub size: Option<[f64; 2]>,
    pub slots: Vec<String>,
    /// The image slots (an asset's `sid`, or a default thorvg parses as an asset): the only
    /// ones an image goes to, and the only ones it may (thorvg reads a slot as its property's
    /// type).
    pub image_slots: Vec<String>,
    /// The slots of `slots` some property or asset under `layers` or `assets` names (`sid`):
    /// the only ones thorvg applies (`check::bound_values`). A declared slot nothing binds is
    /// not here.
    pub bound: BTreeSet<String>,
    pub texts: Vec<TextSlot>,
    pub fonts: Vec<TemplateFont>,
}

/// The image asset id of text slot `id`.
pub fn image_sid(id: &str) -> String {
    format!("fin-text:{id}")
}

/// What `prepare` writes where a text slot's raster goes: a JSON string no template holds
/// (`prepare` refuses one that does), replaced whole, quotes included, by `instantiate`.
const MARKER: &str = "fin-text-marker:";

fn marker(i: usize, field: &str) -> String {
    format!("{MARKER}{i}:{field}")
}

impl Prepared {
    /// The JSON to load: the template itself, or, with text slots, the rewritten template with
    /// each text slot's image from `texts` (by slot id; a slot not given draws nothing).
    pub fn instantiate<'a>(
        &'a self,
        original: &'a [u8],
        texts: &[(&str, &TextImage)],
    ) -> Result<std::borrow::Cow<'a, [u8]>, CoreError> {
        let Some(json) = &self.json else {
            return Ok(std::borrow::Cow::Borrowed(original));
        };
        if self.texts.is_empty() {
            return Ok(std::borrow::Cow::Borrowed(json));
        }
        let mut text = String::from_utf8(json.clone()).map_err(|e| invalid(&e.to_string()))?;
        let empty = TextImage {
            image: SlotImage {
                size: fin_media::Size::new(1, 1),
                rgba8: vec![0; 4],
            },
            at: [0.0, 0.0],
            scale: 1.0,
        };
        let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
        for (i, slot) in self.texts.iter().enumerate() {
            let t = texts
                .iter()
                .find(|(id, _)| *id == slot.id)
                .map_or(&empty, |(_, t)| *t);
            let k = if t.scale.is_finite() && t.scale > 0.0 {
                100.0 / t.scale
            } else {
                100.0
            };
            let values = [
                ("p", json!([finite(t.at[0]), finite(t.at[1]), 0.0])),
                ("s", json!([k, k, 100.0])),
                ("w", json!(t.image.size.width)),
                ("h", json!(t.image.size.height)),
                ("img", json!(png_data_url(&t.image)?)),
            ];
            for (field, v) in values {
                text = text.replace(&format!("\"{}\"", marker(i, field)), &v.to_string());
            }
        }
        Ok(std::borrow::Cow::Owned(text.into_bytes()))
    }
}

/// `TEMPLATE_INVALID {reason: loadFailed}` with `why`.
pub fn invalid(why: &str) -> CoreError {
    CoreError::new(
        "TEMPLATE_INVALID",
        format!("the Lottie template cannot be read: {why}"),
    )
    .with_details(json!({ "reason": "loadFailed", "why": why }))
    .with_fix(
        "re-export the template from its authoring tool (no expressions, valid glyphs) and add it again",
    )
}

#[derive(Deserialize)]
struct Top<'a> {
    #[serde(borrow, default)]
    slots: Option<&'a RawValue>,
    #[serde(borrow, default)]
    layers: Option<&'a RawValue>,
    #[serde(borrow, default)]
    fonts: Option<&'a RawValue>,
    #[serde(borrow, default)]
    assets: Option<&'a RawValue>,
    #[serde(default)]
    fr: Option<f64>,
    #[serde(default)]
    w: Option<f64>,
    #[serde(default)]
    h: Option<f64>,
}

fn tree(raw: Option<&RawValue>, key: &str) -> Result<Option<Value>, CoreError> {
    let Some(raw) = raw else { return Ok(None) };
    if raw.get().len() > TREE_LIMIT {
        return Err(invalid(&format!("{key} is larger than 1 MiB")));
    }
    serde_json::from_str(raw.get())
        .map(Some)
        .map_err(|e| invalid(&format!("malformed {key}: {e}")))
}

/// An asset's slot id (every other field skipped as it is read).
#[derive(Deserialize)]
struct AssetSid<'a> {
    #[serde(borrow, default)]
    sid: Option<&'a RawValue>,
}

/// The `sid` strings of `assets` (an array of objects; anything else names none).
fn asset_sids(assets: Option<&RawValue>) -> Vec<String> {
    let Some(list) = assets.and_then(|a| serde_json::from_str::<Vec<&RawValue>>(a.get()).ok())
    else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|a| serde_json::from_str::<AssetSid<'_>>(a.get()).ok()?.sid)
        .filter_map(|s| serde_json::from_str::<String>(s.get()).ok())
        .collect()
}

/// A default thorvg would parse as an asset (module docs): its `p.p` is a string.
fn is_image(slot: &Value) -> bool {
    slot.get("p")
        .and_then(|p| p.get("p"))
        .is_some_and(Value::is_string)
}

/// A slot's text document: its value `p.k` is keyframes and the first one's `s` has `t`.
fn text_document(slot: &Value) -> Option<&Value> {
    let s = slot.get("p")?.get("k")?.as_array()?.first()?.get("s")?;
    s.get("t").is_some_and(Value::is_string).then_some(s)
}

fn fonts_of(fonts: Option<Value>) -> Vec<TemplateFont> {
    let list = fonts
        .as_ref()
        .and_then(|f| f.get("list"))
        .and_then(Value::as_array);
    let text = |f: &Value, k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    list.map(|l| {
        l.iter()
            .map(|f| TemplateFont {
                name: text(f, "fName"),
                family: text(f, "fFamily"),
                style: text(f, "fStyle"),
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Reads what `json` declares and, when it has text slots, rewrites their layers (module
/// docs). `TEMPLATE_INVALID {reason: loadFailed}` for JSON that is not a template object;
/// `MEDIA_LIMIT {limit: lottieBytes}` for a template with text slots past [`REWRITE_LIMIT`].
pub fn prepare(json: &[u8]) -> Result<Prepared, CoreError> {
    if json.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(invalid("the animation is not a JSON object"));
    }
    let top: Top<'_> =
        serde_json::from_slice(json).map_err(|e| invalid(&format!("malformed JSON: {e}")))?;
    let slots = tree(top.slots, "slots")?;
    let fonts = fonts_of(tree(top.fonts, "fonts")?);
    let (mut ids, mut texts, mut image_slots) = (Vec::new(), Vec::new(), Vec::<String>::new());
    let mut stripped = false;
    if let Some(Value::Object(slots)) = &slots {
        for (id, slot) in slots {
            match text_document(slot) {
                Some(doc) => texts.push(TextSlot {
                    id: id.clone(),
                    doc: TextDoc::from_json(doc),
                }),
                None => {
                    if is_image(slot) {
                        image_slots.push(id.clone());
                        stripped = true;
                    }
                    ids.push(id.clone());
                }
            }
        }
    }
    for sid in asset_sids(top.assets) {
        if texts.iter().any(|t: &TextSlot| t.id == sid) {
            continue;
        }
        if !image_slots.contains(&sid) {
            image_slots.push(sid.clone());
        }
        if !ids.contains(&sid) {
            ids.push(sid);
        }
    }
    let bound = super::sids::bound(&[top.layers, top.assets], &ids);
    let prepared = |json| Prepared {
        json,
        fr: top.fr.filter(|f| f.is_finite()),
        size: top
            .w
            .zip(top.h)
            .filter(|(w, h)| w.is_finite() && h.is_finite())
            .map(|(w, h)| [w, h]),
        slots: ids.clone(),
        image_slots: image_slots.clone(),
        bound: bound.clone(),
        texts: texts.clone(),
        fonts: fonts.clone(),
    };
    if texts.is_empty() {
        // thorvg 1.1.3 crashes at load applying a default image slot (`is_image`): the
        // defaults leave, spliced out of the text where `slots` was (the assets keep their own
        // pictures, so nothing drawn changes).
        let json = match (stripped, top.slots, slots) {
            (true, Some(raw), Some(Value::Object(mut m))) => {
                m.retain(|_, v| !is_image(v));
                let at = raw.get().as_ptr() as usize - json.as_ptr() as usize;
                let mut out = Vec::with_capacity(json.len());
                out.extend_from_slice(&json[..at]);
                out.extend_from_slice(Value::Object(m).to_string().as_bytes());
                out.extend_from_slice(&json[at + raw.get().len()..]);
                Some(out)
            }
            _ => None,
        };
        return Ok(prepared(json));
    }
    if json.len() > REWRITE_LIMIT {
        return Err(CoreError::new(
            "MEDIA_LIMIT",
            format!(
                "a Lottie template with text slots is at most {} MiB",
                REWRITE_LIMIT >> 20
            ),
        )
        .with_details(
            json!({ "limit": "lottieBytes", "value": json.len(), "max": REWRITE_LIMIT }),
        ));
    }
    if json.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()) {
        return Err(invalid(&format!(
            "the template holds the reserved text {MARKER:?}"
        )));
    }
    let mut root: Value =
        serde_json::from_slice(json).map_err(|e| invalid(&format!("malformed JSON: {e}")))?;
    rewrite(&mut root, &texts);
    let body = serde_json::to_vec(&root).map_err(|e| invalid(&e.to_string()))?;
    Ok(prepared(Some(body)))
}

fn rewrite(root: &mut Value, texts: &[TextSlot]) {
    let index = |id: &str| texts.iter().position(|t| t.id == id);
    let is_text = |id: &str| index(id).is_some();
    if let Some(Value::Object(slots)) = root.get_mut("slots") {
        slots.retain(|id, v| !is_text(id) && !is_image(v));
    }
    if let Some(Value::Array(layers)) = root.get_mut("layers") {
        rewrite_layers(layers, &index);
    }
    let assets = root
        .as_object_mut()
        .expect("checked to be an object")
        .entry("assets")
        .or_insert_with(|| json!([]));
    if !assets.is_array() {
        *assets = json!([]);
    }
    let assets = assets.as_array_mut().expect("an array");
    for a in assets.iter_mut() {
        if let Some(Value::Array(layers)) = a.get_mut("layers") {
            rewrite_layers(layers, &index);
        }
    }
    for (i, t) in texts.iter().enumerate() {
        assets.push(json!({
            "id": image_sid(&t.id), "w": marker(i, "w"), "h": marker(i, "h"), "e": 1, "u": "",
            "p": marker(i, "img"),
        }));
    }
}

/// The text slot a text layer's document names (`ty` 5, `t.d.sid`).
fn text_sid(l: &Value) -> Option<&str> {
    if l.get("ty").and_then(Value::as_i64) != Some(5) {
        return None;
    }
    l.get("t")?.get("d")?.get("sid")?.as_str()
}

fn rewrite_layers(layers: &mut Vec<Value>, index: &dyn Fn(&str) -> Option<usize>) {
    if !layers.iter().any(|l| text_sid(l).and_then(index).is_some()) {
        return;
    }
    let mut next = layers
        .iter()
        .filter_map(|l| l.get("ind").and_then(Value::as_i64))
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let mut out = Vec::with_capacity(layers.len() + 4);
    for mut l in layers.drain(..) {
        let Some((id, i)) = text_sid(&l).and_then(|s| Some((s.to_string(), index(s)?))) else {
            out.push(l);
            continue;
        };
        let obj: &mut Map<String, Value> = l.as_object_mut().expect("a layer object");
        let ind = match obj.get("ind").and_then(Value::as_i64) {
            Some(i) => i,
            None => {
                let i = next;
                next = next.saturating_add(1);
                obj.insert("ind".into(), json!(i));
                i
            }
        };
        obj.insert("ty".into(), json!(3));
        obj.remove("t");
        let opacity = obj
            .get("ks")
            .and_then(|k| k.get("o"))
            .cloned()
            .unwrap_or_else(|| json!({ "a": 0, "k": 100 }));
        let get = |k: &str, d: Value| obj.get(k).cloned().unwrap_or(d);
        let image = json!({
            "ty": 2, "nm": format!("fin-text {id}"), "refId": image_sid(&id),
            "ind": next, "parent": ind, "ip": get("ip", json!(0)), "op": get("op", json!(0)),
            "st": get("st", json!(0)), "sr": get("sr", json!(1)), "bm": get("bm", json!(0)),
            "ao": 0,
            "ks": {
                "o": opacity,
                "r": { "a": 0, "k": 0 },
                "a": { "a": 0, "k": [0, 0, 0] },
                "p": { "a": 0, "k": marker(i, "p") },
                "s": { "a": 0, "k": marker(i, "s") },
            },
        });
        next = next.saturating_add(1);
        out.push(l);
        out.push(image);
    }
    *layers = out;
}

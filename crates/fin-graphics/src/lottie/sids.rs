//! The slots a template binds (`Prepared::bound`): the `sid` strings at the places thorvg
//! 1.1.3's parser registers a slot (`LottieParser::registerSlot`), under its `layers` or
//! `assets` at any depth (a precomp's layers too): a property's `sid` (one beside a `k`
//! member: `parseProperty` and the other `parseCommon(obj, prop, key)` callers), and an image
//! asset's (`parseAsset`: a `p` string that is a `data:image/` URL or comes with a non-zero `w`
//! or `h`). A `sid` anywhere else (a layer, a shape item, a precomp or audio asset, inside
//! `slots` itself) registers nothing and binds nothing. Read as a stream over the members' text
//! (no tree), keeping only ids the template declares, so what is kept is bounded by its
//! `slots`. An escaped key is the key it spells, as thorvg reads it. A member nested past
//! serde_json's depth limit cannot be read to its end: then every declared slot counts as
//! bound, so none is skipped unchecked.
//!
//! Not mirrored, by decision (#239): which properties thorvg reaches. A property of something it
//! skips unparsed (an unsupported modifier such as Twist `tw` or Merge Paths `mm`, an unknown
//! shape type) counts as bound but registers nothing, so a document of only such slots is
//! refused (the look's `TEMPLATE_INVALID {reason: slots}`), while one beside a registered slot
//! is taken and the unregistered value dropped. `media.templateCheck` sets each bound slot
//! alone before it sets them all, so thorvg itself refuses such a template there, at add, and a
//! look never meets one that passed. Mirroring the parser's reach here instead would be a copy
//! of thorvg's object, layer and property dispatch that a thorvg update could outgrow without
//! any test failing; the check asks the thorvg linked. A split position's `sid` (`p` with `x`
//! and `y`, no `k`) registers but is not counted; thorvg draws the split coordinates, so
//! nothing is lost.

use std::collections::BTreeSet;
use std::fmt;

use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;

/// The ids of `known` that a property's `sid` in `layers` or `assets`, or an image asset's,
/// names (module docs).
pub(crate) fn bound(
    layers: Option<&RawValue>,
    assets: Option<&RawValue>,
    known: &[String],
) -> BTreeSet<String> {
    let known_set: BTreeSet<&str> = known.iter().map(String::as_str).collect();
    let mut found: BTreeSet<String> = image_asset_sids(assets)
        .filter(|s| known_set.contains(s.as_str()))
        .collect();
    for raw in [layers, assets].iter().flatten() {
        let walk = Walk {
            known: &known_set,
            found: &mut found,
        };
        let mut de = serde_json::Deserializer::from_str(raw.get());
        if walk.deserialize(&mut de).is_err() {
            return known.iter().cloned().collect();
        }
    }
    found
}

/// An asset's members thorvg's `parseAsset` reads to make an image (the rest skipped).
#[derive(Deserialize)]
struct Asset<'a> {
    #[serde(borrow, default)]
    sid: Option<&'a RawValue>,
    #[serde(borrow, default)]
    p: Option<&'a RawValue>,
    #[serde(borrow, default)]
    w: Option<&'a RawValue>,
    #[serde(borrow, default)]
    h: Option<&'a RawValue>,
}

/// The `sid` strings of the image assets of `assets` (module docs).
fn image_asset_sids(assets: Option<&RawValue>) -> impl Iterator<Item = String> {
    let list = assets
        .and_then(|a| serde_json::from_str::<Vec<&RawValue>>(a.get()).ok())
        .unwrap_or_default();
    let text = |r: Option<&RawValue>| r.and_then(|r| serde_json::from_str::<String>(r.get()).ok());
    let size = |r: Option<&RawValue>| r.and_then(|r| serde_json::from_str::<f64>(r.get()).ok());
    list.into_iter().filter_map(move |a| {
        let a = serde_json::from_str::<Asset<'_>>(a.get()).ok()?;
        let data = text(a.p)?;
        let sized = [a.w, a.h]
            .into_iter()
            .any(|r| size(r).is_some_and(|v| v != 0.0));
        (data.starts_with("data:image/") || sized).then(|| text(a.sid))?
    })
}

/// One value of the template, walked for `sid` members.
struct Walk<'a> {
    known: &'a BTreeSet<&'a str>,
    found: &'a mut BTreeSet<String>,
}

impl Walk<'_> {
    fn inner(&mut self) -> Walk<'_> {
        Walk {
            known: self.known,
            found: self.found,
        }
    }
}

impl<'de> DeserializeSeed<'de> for Walk<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

/// Whether a member's key is `sid` or `k`, read without keeping it.
enum Key {
    Sid,
    K,
    Other,
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Key, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Key;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a key")
            }
            fn visit_str<E>(self, k: &str) -> Result<Key, E> {
                Ok(match k {
                    "sid" => Key::Sid,
                    "k" => Key::K,
                    _ => Key::Other,
                })
            }
        }
        d.deserialize_str(V)
    }
}

/// A `sid` member's value: its string when `known` holds it.
struct Sid<'a>(&'a BTreeSet<&'a str>);

impl<'de> DeserializeSeed<'de> for Sid<'_> {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Option<String>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Sid<'_> {
    type Value = Option<String>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a slot id")
    }
    fn visit_str<E>(self, v: &str) -> Result<Option<String>, E> {
        Ok(self.0.contains(v).then(|| v.to_string()))
    }
    fn visit_bool<E>(self, _: bool) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_unit<E>(self) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Option<String>, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Option<String>, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(None)
    }
}

impl<'de> Visitor<'de> for Walk<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a Lottie value")
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element_seed(self.inner())?.is_some() {}
        Ok(())
    }
    /// An object: its `sid` binds only if a `k` member makes it a property (module docs).
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        let (mut sid, mut property) = (None, false);
        while let Some(key) = map.next_key::<Key>()? {
            match key {
                Key::Sid => sid = map.next_value_seed(Sid(self.known))?,
                Key::K => {
                    property = true;
                    map.next_value_seed(self.inner())?;
                }
                Key::Other => map.next_value_seed(self.inner())?,
            }
        }
        if let Some(id) = sid.filter(|_| property) {
            self.found.insert(id);
        }
        Ok(())
    }
}

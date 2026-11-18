//! The slots a template binds (`Prepared::bound`): every `sid` string a member under its
//! `layers` or `assets` names, at any depth (a property's slot, an image asset's, a precomp's
//! layers'), as thorvg's parser registers them; a `sid` in `slots` itself binds nothing. Read
//! as a stream over the members' text (no tree), keeping only ids the template declares, so
//! what is kept is bounded by its `slots`. An escaped key is the key it spells, as thorvg reads
//! it. A member nested past serde_json's depth limit cannot be read to its end: then every
//! declared slot counts as bound, so none is skipped unchecked.

use std::collections::BTreeSet;
use std::fmt;

use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;

/// The ids of `known` that a `sid` in any of `members` names (module docs).
pub(crate) fn bound(members: &[Option<&RawValue>], known: &[String]) -> BTreeSet<String> {
    let known_set: BTreeSet<&str> = known.iter().map(String::as_str).collect();
    let mut found = BTreeSet::new();
    for raw in members.iter().flatten() {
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

/// Whether a member's key is `sid`, read without keeping it.
enum Key {
    Sid,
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
                Ok(if k == "sid" { Key::Sid } else { Key::Other })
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
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<Key>()? {
            match key {
                Key::Sid => {
                    if let Some(id) = map.next_value_seed(Sid(self.known))? {
                        self.found.insert(id);
                    }
                }
                Key::Other => map.next_value_seed(self.inner())?,
            }
        }
        Ok(())
    }
}

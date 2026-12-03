//! Duplicate object keys (plan 8H Task 27): JSON leaves them undefined and readers disagree (serde
//! keeps the last, others the first), so a manifest could show one reader a permissive backend
//! licence and another a copyleft one. Any object in the manifest with a key twice is refused as
//! `PLUGIN_MANIFEST_INVALID {path, reason: duplicateKey}`, `path` the second key's pointer.

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};

/// The pointer of the first key repeated in an object of `text`, if any (`None` too when the
/// text is not JSON: the parse reports that).
pub(super) fn first_duplicate(text: &str) -> Option<String> {
    let mut de = serde_json::Deserializer::from_str(text);
    match Walk(String::new()).deserialize(&mut de) {
        Err(e) => e
            .to_string()
            .strip_prefix(MARK)
            .map(|rest| rest.split(" at line ").next().unwrap_or(rest).to_string()),
        Ok(()) => None,
    }
}

const MARK: &str = "duplicate key at ";

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

struct Walk(String);

impl<'de> DeserializeSeed<'de> for Walk {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Walk {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON")
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        let mut i = 0usize;
        while a
            .next_element_seed(Walk(format!("{}/{i}", self.0)))?
            .is_some()
        {
            i += 1;
        }
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = a.next_key::<String>()? {
            let at = format!("{}/{}", self.0, escape(&key));
            if !seen.insert(key) {
                return Err(A::Error::custom(format!("{MARK}{at}")));
            }
            a.next_value_seed(Walk(at))?;
        }
        Ok(())
    }
}

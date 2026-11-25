//! A closed enum's value as a registry signs it (sp8 §6.1, #652): a value this host knows, or
//! one a newer host added, kept by its spelling so a new value never hides a version. The
//! manifest stays strict; only the registry's signed `custom` reads `kind` and `platforms`
//! through this.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::manifest::Platform;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
pub enum Lenient<T> {
    Known(T),
    /// A spelling this host does not know.
    Unknown(String),
}

impl<T> Lenient<T> {
    /// The value, when this host knows it.
    pub fn known(&self) -> Option<&T> {
        match self {
            Lenient::Known(t) => Some(t),
            Lenient::Unknown(_) => None,
        }
    }
}

impl Lenient<Platform> {
    pub fn as_str(&self) -> &str {
        match self {
            Lenient::Known(p) => p.as_str(),
            Lenient::Unknown(s) => s,
        }
    }
}

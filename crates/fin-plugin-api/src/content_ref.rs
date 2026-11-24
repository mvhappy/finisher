//! `@<publisher>/<pack>:<name>`: one named contribution of a content pack (a caption style, 8A
//! Task 12c; a format template, 6E Task 2b). `<name>` is `[a-z0-9][a-z0-9-]{0,63}`, the rule
//! every content name in a manifest follows, so it never holds `@`, `/` or `:`; a bare name
//! (`av1-web`) is never a reference and always means the host's own (first-party) content, so a
//! pack can never shadow it.
//!
//! It lives here because every side that takes a reference links this crate and nothing heavier:
//! `fin` (which links no media crate) and `finisherd` through `fin-node`
//! (`Registry.parseContentRef`).

use std::fmt;

use crate::manifest::{IdError, PluginId};

/// `[a-z0-9][a-z0-9-]{0,63}`: a content name in a pack (a caption style, a command, a format
/// template).
pub fn is_content_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// A parsed `@<publisher>/<pack>:<name>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentRef {
    pub id: PluginId,
    pub name: String,
}

/// Why a string is not a content reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentRefError {
    /// Not `@<id>:<name>` (a bare name among them).
    Shape,
    /// The part before `:` is not a plugin id.
    Id(IdError),
    /// The part after `:` is not a content name.
    Name,
}

impl ContentRefError {
    /// `refShape`, `refName`, or the id's own reason (`idShape`, `idPublisher`, `idName`).
    pub fn reason(self) -> &'static str {
        match self {
            ContentRefError::Shape => "refShape",
            ContentRefError::Id(e) => e.reason(),
            ContentRefError::Name => "refName",
        }
    }
}

impl fmt::Display for ContentRefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContentRefError::Shape => {
                f.write_str("a pack's content is named @<publisher>/<pack>:<name>")
            }
            ContentRefError::Id(e) => e.fmt(f),
            ContentRefError::Name => f.write_str(
                "a content name is 1 to 64 of [a-z0-9-], starting with a letter or digit",
            ),
        }
    }
}

impl std::error::Error for ContentRefError {}

impl ContentRef {
    pub fn parse(s: &str) -> Result<ContentRef, ContentRefError> {
        if !s.starts_with('@') {
            return Err(ContentRefError::Shape);
        }
        let (id, name) = s.split_once(':').ok_or(ContentRefError::Shape)?;
        let id = PluginId::parse(id).map_err(ContentRefError::Id)?;
        if !is_content_name(name) {
            return Err(ContentRefError::Name);
        }
        Ok(ContentRef {
            id,
            name: name.to_string(),
        })
    }
}

impl fmt::Display for ContentRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.id, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A caption style copied from a pack records this reference as its `origin` (#316), whose
    /// structural cap is `fin_core::MAX_STYLE_ORIGIN_BYTES`: the longest reference this grammar
    /// admits is exactly that long, so every pack style can be copied.
    #[test]
    fn the_longest_reference_is_a_style_origins_cap() {
        let publisher = format!("a{}", "b".repeat(38));
        let longest = format!("@{publisher}/{}:{}", "c".repeat(64), "d".repeat(64));
        ContentRef::parse(&longest).unwrap();
        assert_eq!(longest.len(), fin_core::MAX_STYLE_ORIGIN_BYTES);
        fin_core::check_style_origin(&longest).unwrap();
        for longer in [
            format!("@{publisher}b/{}:{}", "c".repeat(64), "d".repeat(64)),
            format!("@{publisher}/{}:{}", "c".repeat(65), "d".repeat(64)),
            format!("@{publisher}/{}:{}", "c".repeat(64), "d".repeat(65)),
        ] {
            assert!(ContentRef::parse(&longer).is_err(), "{longer}");
        }
    }
}

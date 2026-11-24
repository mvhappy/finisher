//! Whose undo stack a record is on (arch D44, #309): one stack for the owner, whatever device
//! or `$FIN_AUTHOR` wrote the record, and one per non-person author (an agent session, an MCP
//! client, a plugin, a policy, the system).
//!
//! A record's key is [`stack_key`] of its author, except an `undo` or `redo` record that names
//! a `stack` (a person acting on a session's stack, a rollback): [`StackKey::of_record`]. The
//! key of an author with a reserved kind prefix is the author itself; every other author is a
//! person, and the open core has one person, the owner (arch D53). A person's principal may
//! not send a reserved author ([`is_reserved_author`]), so a person-written record never lands
//! on another stack by its label.

use std::fmt;

use crate::record::RecordKind;

/// The author kinds whose stacks are their own: `<kind>:<rest>`.
pub const RESERVED_AUTHOR_KINDS: [&str; 5] = ["agent", "mcp", "plugin", "policy", "system"];

/// What `Owner` is written as.
const OWNER: &str = "owner";

/// An undo stack: the owner's, or one non-person author's.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StackKey {
    /// Every person author: `fin`, any `$FIN_AUTHOR`, `device:<id>`, legacy person authors.
    Owner,
    /// A reserved author's own stack, keyed by the author (`agent:<role>:<session>`).
    Own(String),
}

/// Whether `author` has a reserved kind prefix ([`RESERVED_AUTHOR_KINDS`]): `<kind>:` and
/// anything after it, the kind matched exactly.
pub fn is_reserved_author(author: &str) -> bool {
    author
        .split_once(':')
        .is_some_and(|(kind, _)| RESERVED_AUTHOR_KINDS.contains(&kind))
}

/// The stack `author`'s own records are on (module docs).
pub fn stack_key(author: &str) -> StackKey {
    if is_reserved_author(author) {
        StackKey::Own(author.to_string())
    } else {
        StackKey::Owner
    }
}

impl StackKey {
    /// `s` as written by [`fmt::Display`]: `owner`, or a reserved author. `None` otherwise.
    pub fn parse(s: &str) -> Option<StackKey> {
        if s == OWNER {
            Some(StackKey::Owner)
        } else if is_reserved_author(s) {
            Some(StackKey::Own(s.to_string()))
        } else {
            None
        }
    }

    /// The stack a record of `kind` by `author` is on: an `undo` or `redo` record's readable
    /// `stack`, else `stack_key(author)`. A `stack` on any other kind says nothing (an edit, a
    /// merge, a pick, a revert is its author's unit), and one that does not parse is ignored.
    pub fn of_record(kind: RecordKind, author: &str, stack: Option<&str>) -> StackKey {
        match (kind, stack.and_then(StackKey::parse)) {
            (RecordKind::Undo | RecordKind::Redo, Some(k)) => k,
            _ => stack_key(author),
        }
    }

    /// The `stack` an `undo` or `redo` record by `author` on this stack carries: `None` when
    /// it is the author's own, so every such record keeps its bytes.
    pub fn written_for(&self, author: &str) -> Option<String> {
        (*self != stack_key(author)).then(|| self.to_string())
    }
}

impl fmt::Display for StackKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StackKey::Owner => f.write_str(OWNER),
            StackKey::Own(author) => f.write_str(author),
        }
    }
}

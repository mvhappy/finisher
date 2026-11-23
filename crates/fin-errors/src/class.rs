//! An error's class: what a caller does about it, and `fin`'s exit code (arch §9 item 7).

use std::fmt;
use std::str::FromStr;

/// The class of an error code. A code no row lists is [`Class::Internal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    /// A request that can never succeed as sent (exit 2).
    Usage,
    /// Well-formed, but refused by validation (exit 3).
    Validation,
    /// The state does not take this now (exit 4); a job that ended without succeeding too.
    Conflict,
    /// Could not be done now; may succeed later (exit 5).
    Unavailable,
    /// A bug or anything unclassified (exit 6).
    Internal,
    /// Needs a different principal, usually a person: never retried (exit 7).
    Denied,
    /// A person has been asked: wait, then repeat (exit 8).
    Pending,
}

impl Class {
    pub const ALL: [Class; 7] = [
        Class::Usage,
        Class::Validation,
        Class::Conflict,
        Class::Unavailable,
        Class::Internal,
        Class::Denied,
        Class::Pending,
    ];

    /// `fin`'s exit code for this class.
    pub const fn exit(self) -> i32 {
        match self {
            Class::Usage => 2,
            Class::Validation => 3,
            Class::Conflict => 4,
            Class::Unavailable => 5,
            Class::Internal => 6,
            Class::Denied => 7,
            Class::Pending => 8,
        }
    }

    /// The class's name in the ledger and the generated catalogue.
    pub const fn name(self) -> &'static str {
        match self {
            Class::Usage => "usage",
            Class::Validation => "validation",
            Class::Conflict => "conflict",
            Class::Unavailable => "unavailable",
            Class::Internal => "internal",
            Class::Denied => "denied",
            Class::Pending => "pending",
        }
    }
}

impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Class {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Class::ALL
            .into_iter()
            .find(|c| c.name() == s)
            .ok_or_else(|| format!("unknown class {s:?}"))
    }
}

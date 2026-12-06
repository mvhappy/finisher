//! Whether a session's copy of the branch may write ([`Session::writable`]), and what makes it
//! read-only for good: a copy that skipped what a newer Finisher wrote (arch D39), and a server
//! that cannot read this build's edits (#720).

use fin_core::upgrade::floor_for;
use fin_core::{CoreError, MIN_READER_SCHEMA, SCHEMA_VERSION};
use serde_json::{Value, json};

use crate::core::session::Session;

impl Session {
    /// Whether this copy may write (gates plan Task 6, arch D39): yes unless it is partial,
    /// then `NEWER_FORMAT {kind: "branch", class: "additive", sinceRev, schemaVersion,
    /// supported}`: it skipped something a newer Finisher wrote at `sinceRev` and its checks
    /// know nothing of it. Owner decision (2026-11-23, #298): a copy that understood every
    /// record in full sends at its own version (the server stores at its own). `commitGuarded`
    /// (`@finisher/preview`), [`Session::propose`], [`Session::send_form`] and
    /// [`Session::mark_sent`] ask it before anything is sent, so nothing more goes once it
    /// refuses. The client's queue (`@finisher/preview` `PendingQueue`, D50 plan Task 5 review
    /// fix 4) then withdraws every queued tx with that error at once; the sent one waits for its
    /// own answer, and later known records keep applying.
    ///
    /// A server below this build's reader floor ([`fin_core::MIN_READER_SCHEMA`]: a breaking
    /// step ahead, #720) cannot read what this build writes: `SERVER_TOO_OLD {serverSchema,
    /// clientSchema}`, final (the copy follows, read-only, until the server is updated). A
    /// server at or above the floor judges this build's edits itself; once it refused them all
    /// ([`Session::server_refused`]), that `SERVER_TOO_OLD` is this copy's answer too.
    pub fn writable(&self) -> Result<(), CoreError> {
        if let Some(server) = self.server_schema.filter(|&v| v < MIN_READER_SCHEMA) {
            return Err(server_too_old(server, SCHEMA_VERSION));
        }
        if let Some((server, client)) = self.refused {
            return Err(server_too_old(server, client));
        }
        let Some(m) = self.partial else {
            return Ok(());
        };
        Err(CoreError::new(
            "NEWER_FORMAT",
            format!(
                "this copy of the branch skipped what Finisher model {} wrote at rev {}: it can follow but not edit",
                m.schema_version, m.since_rev
            ),
        )
        .with_details(json!({
            "kind": "branch", "class": "additive", "sinceRev": m.since_rev,
            "schemaVersion": m.schema_version, "supported": SCHEMA_VERSION,
        }))
        .with_fix("update Finisher to edit this project"))
    }

    /// The floor to send beside a tx at `version` (`minSchemaVersion`, #720, owner ruling option
    /// 1): this build's reader floor ([`floor_for`]) when `version` is this build's and the
    /// served snapshot says the server is behind it, so the older server judges the edit by its
    /// strict read; `None` otherwise (a server at this build's version gets the form it always
    /// got).
    pub fn send_floor(&self, version: u32) -> Option<u32> {
        let behind = self.server_schema.is_some_and(|s| s < SCHEMA_VERSION);
        (behind && version == SCHEMA_VERSION)
            .then(|| floor_for(SCHEMA_VERSION))
            .flatten()
    }

    /// The server refused a write of this copy, a tx at `schema_version`, with `error` (#720).
    /// Final when the server cannot read this build's edits at all: `SERVER_TOO_OLD`, or the
    /// `SCHEMA_VERSION {expected}` of a server built before #720's write path, `expected`
    /// below `schema_version`. Then it returns that `SERVER_TOO_OLD {serverSchema,
    /// clientSchema}` and [`Session::writable`] refuses with it from now on ([`Session::propose`],
    /// [`Session::send_form`], [`Session::mark_sent`]: nothing more is sent); a copy read again
    /// asks the server afresh. Any other refusal (`EDIT_TOO_NEW`: that edit only) is `None` and
    /// changes nothing.
    pub fn server_refused(&mut self, error: &CoreError, schema_version: u32) -> Option<CoreError> {
        let (server, client) = final_refusal(error, schema_version)?;
        self.refused = Some((server, client));
        Some(server_too_old(server, client))
    }
}

/// `SERVER_TOO_OLD {serverSchema, clientSchema}` (#720): the server at `server` cannot read what
/// a client at `client` writes. Final: the fix is the server's update, never a retry or a
/// re-snapshot.
pub fn server_too_old(server: u32, client: u32) -> CoreError {
    CoreError::new(
        "SERVER_TOO_OLD",
        format!(
            "the server runs Finisher model {server}, which cannot read edits of model \
             {client}: this copy can follow but not edit"
        ),
    )
    .with_details(json!({ "serverSchema": server, "clientSchema": client }))
    .with_fix(format!("update the server to model schema {client}"))
}

/// The server's and the client's versions of a final refusal of a tx at `schema_version`
/// ([`Session::server_refused`]); `None` for any other.
pub(super) fn final_refusal(error: &CoreError, schema_version: u32) -> Option<(u32, u32)> {
    let int = |k: &str| {
        error
            .details
            .get(k)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
    };
    let (server, client) = match error.code.as_str() {
        "SERVER_TOO_OLD" => (
            int("serverSchema")?,
            int("clientSchema").unwrap_or(schema_version),
        ),
        "SCHEMA_VERSION" => (int("expected")?, schema_version),
        _ => return None,
    };
    (server < client).then_some((server, client))
}

//! The preview's copy of a branch (6F Task 4): the project `snapshot.get` returned, kept current
//! by the committed transactions `ops.subscribe` streams, and evaluated for frames and audio.
//!
//! - **The committed half.** Each item goes through [`fin_core::apply_committed`], the replay the
//!   server itself runs over stored history (structural checks only, recorded bindings fixing
//!   every id), so the session's project is the server's state at that rev, byte for byte. The
//!   client's own edits are pending transactions over it ([`crate::core::pending`], #321, arch
//!   D50): frames and audio show both, [`state_hash`] of [`Session::project`] the committed state
//!   only, and an own record replaces its prediction. A drag's transient overlays are drawn over
//!   them by frames and audio only ([`crate::core::transient`], [`Session::drawn`]).
//! - **Revisions in order.** An item applies only at `rev + 1`; anything else is
//!   `REV_GAP {have, got}` and changes nothing, and the client re-snapshots.
//! - **Revisions a JS number holds.** Every rev the session takes or reaches is at most
//!   [`MAX_REV`] (2^53 − 1), so it crosses to the render worker exactly; a larger one is
//!   `INVALID_FORMAT` before anything else.
//! - **Client-side fixes.** A replay failure keeps fin-core's code and details, but its fix is
//!   the client's (re-snapshot), not the server's (restore a backup).
//! - **The snapshot's `generation`** is kept as read, for the subscription that follows it.
//! - **One model step behind** (arch D39, #317). A snapshot or item newer than this build whose
//!   floor it meets is read, not refused ([`fin_core::upgrade::read_snapshot`],
//!   [`crate::core::tolerant`]): what this build does not know is skipped, and from the first
//!   value that left anything out the copy is *partial*, following but read-only
//!   ([`Session::writable`]). A floor above this build is `NEWER_FORMAT` `class: "breaking"`.
//! - **One model step ahead** (#720). An item older than this build (its server is older) is
//!   upcast as storage reads its own records ([`fin_core::upgrade::upcast_committed`]) before
//!   it replays, so the copy follows an older server's records.
//! - **Plans are `fin look`'s plans:** [`fin_core::eval::eval_frame`] and
//!   [`fin_core::eval::eval_audio`], hashed by [`plan_hash`] exactly as the look and render
//!   pipelines and the 4C corpus hash them. Without a measurer captions are unmeasured
//!   (`noMeasurer`), as natively; fonts arrive through `Session::set_fonts` (the main build).

use std::collections::BTreeMap;

use fin_core::eval::{AudioPlan, FramePlan, eval_audio, eval_frame};
use fin_core::upgrade::{floor_for, read_snapshot, upcast_committed};
use fin_core::{
    Applied, CommittedTx, CoreError, MIN_READER_SCHEMA, Project, Rational, SCHEMA_VERSION,
    TextMeasurer,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::pending::{Event, Pending, Proposed, Row, SendForm, SentPrediction};
use crate::core::tolerant;
use crate::core::transient::Transient;

/// What the client read the branch at (`snapshot.get`'s `generation`): the database's
/// incarnation and the branch's rewind count, passed back to `ops.subscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Generation {
    pub incarnation: String,
    pub n: u64,
}

/// A timeline's rate, end and resolution ([`Session::timeline`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimelineInfo {
    pub rate: Rational,
    pub end: Rational,
    pub resolution: fin_core::Resolution,
}

/// A branch's project at a revision, with the text measurer captions are laid out with.
pub struct Session {
    pub(super) project: Project,
    rev: u64,
    generation: Option<Generation>,
    pub(super) measurer: Option<Box<dyn TextMeasurer>>,
    pub(super) pending: Pending,
    /// The drag overlays ([`crate::core::transient`]): redrawn whenever the queue's state changes.
    pub(super) transient: Transient,
    partial: Option<PartialMark>,
    /// The served snapshot's `schemaVersion`: the server's own (it serves its head at its
    /// version, `served_project`), kept for [`Session::writable`] (#720).
    server_schema: Option<u32>,
    /// The server's final refusal of this copy's writes ([`Session::server_refused`], #720): the
    /// server's version and the version it could not read. [`Session::writable`] refuses with it.
    refused: Option<(u32, u32)>,
    /// What changed since a client store last asked ([`crate::core::changes`]).
    pub(super) reads: crate::core::changes::Tracker,
}

/// Where the copy became partial: the rev of the first value that left anything out, and that
/// value's schema version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PartialMark {
    since_rev: u64,
    schema_version: u32,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("project", &self.project.id)
            .field("rev", &self.rev)
            .field("generation", &self.generation)
            .field("measured", &self.measurer.is_some())
            .field("pending", &self.pending.rows().len())
            .field("partial", &self.partial)
            .field("server_schema", &self.server_schema)
            .field("refused", &self.refused)
            .finish()
    }
}

/// The largest revision the session holds: `Number.MAX_SAFE_INTEGER`, 2^53 − 1.
pub const MAX_REV: u64 = (1 << 53) - 1;

/// `INVALID_FORMAT` for a revision that is not an integer in `0..=MAX_REV`; `reason` is the
/// value as given.
pub fn invalid_rev(reason: impl std::fmt::Display) -> CoreError {
    CoreError::new(
        "INVALID_FORMAT",
        format!("a revision is a non-negative integer no greater than {MAX_REV}"),
    )
    .with_details(json!({ "what": "rev", "reason": reason.to_string() }))
    .with_fix("pass the rev exactly as the server sent it")
}

/// `rev` if it is at most [`MAX_REV`], else [`invalid_rev`].
fn safe_rev(rev: u64) -> Result<u64, CoreError> {
    if rev <= MAX_REV {
        Ok(rev)
    } else {
        Err(invalid_rev(rev))
    }
}

/// The fix of a `REPLAY_FAILED` the session reports: its copy is what to discard.
const REPLAY_FIX: &str = "this copy of the branch cannot follow the server: read it again with \
     snapshot.get and subscribe from its rev and generation";

/// `INVALID_FORMAT` for input that does not decode as `what`.
fn invalid(what: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::new("INVALID_FORMAT", format!("the {what} does not decode: {e}"))
        .with_details(json!({ "what": what, "reason": e.to_string() }))
        .with_fix(format!("pass the {what} exactly as the server sent it"))
}

impl Session {
    /// The session of `snapshot.get`'s answer: `project_json` (its `project`, read as the store
    /// reads its own: upcast, or one step newer read leniently, [`read_snapshot`]), `rev`, and
    /// `generation_json` when the answer had one. Errors: `INVALID_FORMAT` (either document, or
    /// `rev` above [`MAX_REV`]), and the reader's own (`NEWER_FORMAT` past this build's reach).
    pub fn from_snapshot(
        project_json: &str,
        rev: u64,
        generation_json: Option<&str>,
    ) -> Result<Session, CoreError> {
        let rev = safe_rev(rev)?;
        let value: Value =
            serde_json::from_str(project_json).map_err(|e| invalid("snapshot", e))?;
        let version = value
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        let (project, dropped) = read_snapshot(value)?;
        let partial = dropped.then(|| PartialMark {
            since_rev: rev,
            schema_version: version.unwrap_or(SCHEMA_VERSION),
        });
        let generation = generation_json
            .map(|g| serde_json::from_str(g).map_err(|e| invalid("generation", e)))
            .transpose()?;
        Ok(Session {
            project,
            rev,
            generation,
            measurer: None,
            pending: Pending::default(),
            transient: Transient::default(),
            partial,
            server_schema: version,
            refused: None,
            reads: Default::default(),
        })
    }

    /// Applies one `ops.subscribe` item (a `CommittedTx`) and returns the new rev.
    ///
    /// Errors, each leaving the session as it was: `INVALID_FORMAT` (including a rev above
    /// [`MAX_REV`], checked first); `REV_GAP {have, got}` when the item is not at `rev + 1`
    /// (re-snapshot); `REPLAY_FAILED` from [`fin_core::apply_committed`], with its code and
    /// details and the client's fix (re-snapshot); `NEWER_FORMAT` for an item one step newer
    /// whose floor is above this build (an item whose floor it meets is read tolerantly and may
    /// make the copy partial, module docs); `SCHEMA_VERSION` for an older item with no step up (an
    /// older item is upcast first, [`fin_core::upgrade::upcast_committed`], module docs). A
    /// record of a pending tx resolves it; every record
    /// recomputes the pending ones ([`Session::take_events`] says what happened).
    pub fn apply(&mut self, committed_tx_json: &str) -> Result<u64, CoreError> {
        let value: Value =
            serde_json::from_str(committed_tx_json).map_err(|e| invalid("committed tx", e))?;
        if let Some(version) = tolerant::newer(&value)? {
            return self.apply_newer(value, version);
        }
        let c: CommittedTx = if tolerant::older(&value) {
            upcast_committed(value)?
        } else {
            serde_json::from_value(value).map_err(|e| invalid("committed tx", e))?
        };
        self.next_rev(c.rev)?;
        let applied = fin_core::apply_committed(&self.project, &c.tx, &c.bindings)
            .map_err(|e| e.with_fix(REPLAY_FIX))?;
        Ok(self.advance(&c, applied))
    }

    /// `rev` if it is the one after the session's, else `INVALID_FORMAT` or `REV_GAP`.
    fn next_rev(&self, rev: u64) -> Result<u64, CoreError> {
        let got = safe_rev(rev)?;
        if Some(got) != self.rev.checked_add(1) {
            return Err(rev_gap(self.rev, got));
        }
        Ok(got)
    }

    /// An item one step newer whose floor this build meets ([`tolerant::read`]), replayed with
    /// [`fin_core::apply_committed_tolerant`]; the copy is partial from it when anything was
    /// left out.
    fn apply_newer(&mut self, value: Value, version: u32) -> Result<u64, CoreError> {
        let read = tolerant::read(value, version)?;
        let rev = self.next_rev(read.committed.rev)?;
        let c = &read.committed;
        let (applied, skipped) =
            fin_core::apply_committed_tolerant(&self.project, &c.tx, &c.bindings, &read.dropped)
                .map_err(|e| e.with_fix(REPLAY_FIX))?;
        if self.partial.is_none()
            && (read.unread || !read.dropped.is_empty() || !skipped.is_empty())
        {
            self.partial = Some(PartialMark {
                since_rev: rev,
                schema_version: read.version,
            });
        }
        Ok(self.advance(c, applied))
    }

    /// Takes `applied.project` as the state at `c.rev` and recomputes the pending txs over it;
    /// `applied.inverse` is what the seen-rev judgment (#599) reads of the record.
    fn advance(&mut self, c: &CommittedTx, applied: Applied) -> u64 {
        let was = self.was();
        let before = std::mem::replace(&mut self.project, applied.project);
        self.rev = c.rev;
        let m = self.measurer.as_deref();
        let from = self.pending.events.len();
        self.pending
            .committed(c, &applied.inverse, &before, &self.project, self.rev, m);
        self.redraw_after_record(from);
        self.recorded(was, &before, &applied.diff.shifts);
        self.rev
    }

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

    /// Applies a client transaction (`{txId, author, branch, schemaVersion, ops}`) over the
    /// speculative state and queues it; returns its txId and speculative bindings. Errors are
    /// [`Session::writable`]'s, `INVALID_FORMAT`, `IDEM_KEY_REUSED` (the txId is pending with
    /// other ops, or resolved this session), `INVALID_REQUEST` (a bare speculative id: name it as
    /// `{pending, placeholder}`), `NOT_FOUND` (a `{pending, placeholder}` naming nothing drawn) and
    /// the apply's own; nothing is queued then. The same txId and ops as a pending tx (a retry)
    /// return that one.
    pub fn propose(&mut self, tx_json: &str) -> Result<Proposed, CoreError> {
        self.writable()?;
        let (was, m) = (self.was(), self.measurer.as_deref());
        let out = self.pending.propose(tx_json, &self.project, self.rev, m)?;
        self.redrawn(was);
        Ok(out)
    }

    /// Removes a queued tx (undone before it was sent) and recomputes the ones after it.
    pub fn withdraw(&mut self, tx_id: &str) -> Result<(), CoreError> {
        let (was, m) = (self.was(), self.measurer.as_deref());
        self.pending.withdraw(tx_id, &self.project, self.rev, m)?;
        self.redrawn(was);
        Ok(())
    }

    /// The author the server stamps on this session's writes (the embedder's, from
    /// `auth.whoami`); `None` or empty: unstamped, the default. A stamped session sends each
    /// tx's proposing rev as `seenRev` with the snapshot's generation, and drops a pending tx
    /// the server would refuse for what another author changed since (arch D41, #599;
    /// [`crate::core::pending`]). `INVALID_REQUEST` without a generation: the server takes no
    /// `seenRev` without one.
    pub fn set_author(&mut self, author: Option<&str>) -> Result<(), CoreError> {
        let author = author.filter(|a| !a.is_empty());
        if author.is_some() && self.generation.is_none() {
            return Err(CoreError::new(
                "INVALID_REQUEST",
                "a stamped session needs the snapshot's generation to send seenRev",
            )
            .with_details(json!({ "field": "generation" }))
            .with_fix("read the branch with snapshot.get and pass its generation"));
        }
        self.pending.set_stamp(author.map(str::to_owned), self.rev);
        Ok(())
    }

    /// Whether a stamped session judges its pending txs (it does unless turned off: then it
    /// still sends `seenRev` and the server decides); for tests.
    #[doc(hidden)]
    pub fn set_seen_judgment(&mut self, on: bool) {
        self.pending.set_judging(on);
    }

    /// The pending txs in queue order.
    pub fn pending(&self) -> Vec<Row> {
        self.pending.rows()
    }

    /// The speculative ids of a pending tx while it is drawn.
    pub fn pending_bindings(&self, tx_id: &str) -> Option<&BTreeMap<String, String>> {
        self.pending.bindings(tx_id)
    }

    /// What the sender transmits for `tx_id` (frozen once [`Session::mark_sent`]). Errors are
    /// [`Session::writable`]'s first.
    pub fn send_form(&self, tx_id: &str) -> Result<SendForm, CoreError> {
        self.writable()?;
        let floor = self.send_floor(SCHEMA_VERSION);
        self.pending
            .send_form(tx_id, self.rev, self.generation.as_ref(), floor)
    }

    /// Freezes the send form of the head of the queue and returns it: the sender sends what this
    /// returned, and every retry sends those bytes ([`Session::send_form`] returns them too).
    /// Errors are [`Session::writable`]'s first: nothing is frozen then.
    pub fn mark_sent(&mut self, tx_id: &str) -> Result<SendForm, CoreError> {
        self.writable()?;
        let (was, m) = (self.was(), self.measurer.as_deref());
        let g = self.generation.as_ref();
        let floor = self.send_floor(SCHEMA_VERSION);
        let form = self
            .pending
            .mark_sent(tx_id, &self.project, self.rev, g, floor, m)?;
        self.redrawn(was);
        Ok(form)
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

    /// The server definitively refused the sent tx `tx_id` with `error`: it is dropped with what
    /// names its entities, and the rest are rebased without it. Errors: `NOT_FOUND` (not
    /// pending), `INVALID_REQUEST` (not sent).
    /// A final refusal ([`Session::server_refused`]) makes the copy read-only as well.
    pub fn reject(&mut self, tx_id: &str, error: CoreError) -> Result<(), CoreError> {
        let refused = self
            .pending
            .sent_schema(tx_id)
            .and_then(|v| final_refusal(&error, v));
        let (was, m) = (self.was(), self.measurer.as_deref());
        self.pending
            .reject(tx_id, error, &self.project, self.rev, m)?;
        self.redrawn(was);
        self.refused = self.refused.or(refused);
        Ok(())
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

    /// The sent tx as the server's own rebase predicts it at the head (state and its own
    /// bindings to the client's ids), while it is predicted so.
    pub fn sent_prediction(&self) -> Option<SentPrediction<'_>> {
        self.pending.sent_prediction()
    }

    /// How many records since its `baseRev` the sent tx is predicted over
    /// ([`crate::core::pending::PREDICTION_WINDOW`] by default); for tests.
    #[doc(hidden)]
    pub fn set_prediction_window(&mut self, n: usize) {
        self.pending.set_window(n);
    }

    /// Every name a pending tx's form holds of another one's without a reference to it (#623):
    /// always empty; for tests.
    #[doc(hidden)]
    pub fn pending_untracked(&self) -> Vec<String> {
        self.pending.untracked()
    }

    /// What happened to pending txs since the last call: `resolved`, `rebased`, `dropped`.
    pub fn take_events(&mut self) -> Vec<Event> {
        self.pending.take_events()
    }

    /// The queue's state: the committed one with the drawn pending txs applied (the committed
    /// one itself while none is drawn). Frames show [`Session::drawn`], overlays included.
    pub fn speculative(&self) -> &Project {
        self.pending.speculative().unwrap_or(&self.project)
    }

    /// [`state_hash`] of [`Session::speculative`].
    pub fn speculative_hash(&self) -> String {
        state_hash(self.speculative())
    }

    /// The frame plan of `timeline` at `t` (`eval_frame` with the session's measurer), pending
    /// txs and overlays included.
    pub fn frame(&self, timeline: &str, t: Rational) -> Result<FramePlan, CoreError> {
        eval_frame(self.drawn(), timeline, t, self.measurer.as_deref())
    }

    /// What the player reads of `timeline` (6F Task 16): its rate, its end (the latest item
    /// end, as `fin view` gives it) and its resolution, pending txs and overlays included.
    pub fn timeline(&self, timeline: &str) -> Result<TimelineInfo, CoreError> {
        let tl = self
            .drawn()
            .timelines
            .iter()
            .find(|t| t.id == timeline)
            .ok_or_else(|| {
                CoreError::new("NOT_FOUND", format!("timeline {timeline} does not exist"))
                    .with_details(json!({ "id": timeline, "kind": "timeline" }))
                    .with_fix("use the id of an existing timeline")
            })?;
        Ok(TimelineInfo {
            rate: tl.rate,
            end: fin_core::view::timeline_end(tl)?,
            resolution: tl.resolution,
        })
    }

    /// The audio plan of `timeline` over `[from, to)` (`eval_audio`), pending txs and overlays
    /// included.
    pub fn audio(
        &self,
        timeline: &str,
        from: Rational,
        to: Rational,
    ) -> Result<AudioPlan, CoreError> {
        eval_audio(self.drawn(), timeline, from, to)
    }

    /// The measurer captions are laid out with from now on; `None` leaves them unmeasured
    /// (`noMeasurer`). Task 5's fetched fonts arrive through [`Session::set_fonts`]. The pending
    /// txs are recomputed under it ([`Session::take_events`] says what changed).
    pub fn set_measurer(&mut self, m: Option<Box<dyn TextMeasurer>>) {
        self.measurer = m;
        let (was, m) = (self.was(), self.measurer.as_deref());
        self.pending.remeasure(&self.project, self.rev, m);
        self.redrawn(was);
    }

    /// Captions are measured from now on by `fin_text::Measurer` over `fonts` (the pinned files
    /// fetched through `fonts.url`), as natively over the server's font cache; a pinned file not
    /// among them leaves its captions unmeasured with the faces missing, as natively.
    #[cfg(feature = "main")]
    pub fn set_fonts(&mut self, fonts: crate::core::fonts::FetchedFonts) {
        self.set_measurer(Some(Box::new(fin_text::Measurer::new(
            std::sync::Arc::new(fonts),
        ))));
    }

    /// The committed state at [`Session::rev`].
    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// The snapshot's generation, as read.
    pub fn generation(&self) -> Option<&Generation> {
        self.generation.as_ref()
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
fn final_refusal(error: &CoreError, schema_version: u32) -> Option<(u32, u32)> {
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

/// `REV_GAP {have, got}`: the item is not the next revision.
fn rev_gap(have: u64, got: u64) -> CoreError {
    CoreError::new(
        "REV_GAP",
        format!(
            "the committed tx is at rev {got}, the session at rev {have} needs rev {}",
            have.saturating_add(1)
        ),
    )
    .with_details(json!({ "have": have, "got": got }))
    .with_fix("read the branch again with snapshot.get and subscribe from its rev and generation")
}

/// BLAKE3 of `v`'s compact JSON, lowercase hex: the plan hash of `fin look` and render (plan 6A
/// Decision 4) and of the 4C corpus.
pub fn plan_hash(v: &impl Serialize) -> String {
    let json = serde_json::to_string(v).expect("a plan serialises");
    blake3::hash(json.as_bytes()).to_hex().to_string()
}

/// [`plan_hash`] of a project: the hash the tests compare with fin-store's head (no server RPC
/// exposes one).
pub fn state_hash(p: &Project) -> String {
    plan_hash(p)
}

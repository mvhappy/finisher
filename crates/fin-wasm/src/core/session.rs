//! The preview's copy of a branch (6F Task 4): the project `snapshot.get` returned, kept current
//! by the committed transactions `ops.subscribe` streams, and evaluated for frames and audio.
//!
//! - **The committed half.** Each item goes through [`fin_core::apply_committed`], the replay the
//!   server itself runs over stored history (structural checks only, recorded bindings fixing
//!   every id), so the session's project is the server's state at that rev, byte for byte. The
//!   client's own edits are pending transactions over it ([`crate::core::pending`], #321, arch
//!   D50): frames and audio show both, [`state_hash`] of [`Session::project`] the committed state
//!   only, and an own record replaces its prediction.
//! - **Revisions in order.** An item applies only at `rev + 1`; anything else is
//!   `REV_GAP {have, got}` and changes nothing, and the client re-snapshots.
//! - **Revisions a JS number holds.** Every rev the session takes or reaches is at most
//!   [`MAX_REV`] (2^53 − 1), so it crosses to the render worker exactly; a larger one is
//!   `INVALID_FORMAT` before anything else.
//! - **Client-side fixes.** A replay failure keeps fin-core's code and details, but its fix is
//!   the client's (re-snapshot), not the server's (restore a backup).
//! - **The snapshot's `generation`** is kept as read, for the subscription that follows it.
//! - **Plans are `fin look`'s plans:** [`fin_core::eval::eval_frame`] and
//!   [`fin_core::eval::eval_audio`], hashed by [`plan_hash`] exactly as the look and render
//!   pipelines and the 4C corpus hash them. Without a measurer captions are unmeasured
//!   (`noMeasurer`), as natively; fonts arrive through `Session::set_fonts` (the main build).

use std::collections::BTreeMap;

use fin_core::eval::{AudioPlan, FramePlan, eval_audio, eval_frame};
use fin_core::{CommittedTx, CoreError, Project, Rational, TextMeasurer, upcast_snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::pending::{Event, Pending, Proposed, Row, SendForm, SentPrediction};

/// What the client read the branch at (`snapshot.get`'s `generation`): the database's
/// incarnation and the branch's rewind count, passed back to `ops.subscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Generation {
    pub incarnation: String,
    pub n: u64,
}

/// A branch's project at a revision, with the text measurer captions are laid out with.
pub struct Session {
    project: Project,
    rev: u64,
    generation: Option<Generation>,
    measurer: Option<Box<dyn TextMeasurer>>,
    pending: Pending,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("project", &self.project.id)
            .field("rev", &self.rev)
            .field("generation", &self.generation)
            .field("measured", &self.measurer.is_some())
            .field("pending", &self.pending.rows().len())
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
    /// The session of `snapshot.get`'s answer: `project_json` (its `project`, read through the
    /// snapshot upcaster as the store reads its own), `rev`, and `generation_json` when the
    /// answer had one. Errors: `INVALID_FORMAT` (either document, or `rev` above [`MAX_REV`]), and
    /// the upcaster's own.
    pub fn from_snapshot(
        project_json: &str,
        rev: u64,
        generation_json: Option<&str>,
    ) -> Result<Session, CoreError> {
        let rev = safe_rev(rev)?;
        let value: Value =
            serde_json::from_str(project_json).map_err(|e| invalid("snapshot", e))?;
        let project = upcast_snapshot(value)?;
        let generation = generation_json
            .map(|g| serde_json::from_str(g).map_err(|e| invalid("generation", e)))
            .transpose()?;
        Ok(Session {
            project,
            rev,
            generation,
            measurer: None,
            pending: Pending::default(),
        })
    }

    /// Applies one `ops.subscribe` item (a `CommittedTx`) and returns the new rev.
    ///
    /// Errors, each leaving the session as it was: `INVALID_FORMAT` (including a rev above
    /// [`MAX_REV`], checked first); `REV_GAP {have, got}` when the item is not at `rev + 1`
    /// (re-snapshot); `REPLAY_FAILED` from [`fin_core::apply_committed`], with its code and
    /// details and the client's fix (re-snapshot). A record of a pending tx resolves it; every
    /// record recomputes the pending ones ([`Session::take_events`] says what happened).
    pub fn apply(&mut self, committed_tx_json: &str) -> Result<u64, CoreError> {
        let c: CommittedTx =
            serde_json::from_str(committed_tx_json).map_err(|e| invalid("committed tx", e))?;
        let got = safe_rev(c.rev)?;
        if Some(got) != self.rev.checked_add(1) {
            return Err(rev_gap(self.rev, got));
        }
        let applied = fin_core::apply_committed(&self.project, &c.tx, &c.bindings)
            .map_err(|e| e.with_fix(REPLAY_FIX))?;
        let before = std::mem::replace(&mut self.project, applied.project);
        self.rev = c.rev;
        let m = self.measurer.as_deref();
        let inverse = &applied.inverse;
        self.pending
            .committed(&c, inverse, &before, &self.project, self.rev, m);
        Ok(self.rev)
    }

    /// Whether this copy may propose edits.
    ///
    /// STUB (gates-plan Task 6, `2026-11-23-arch-client-gates.md`): always allows until that
    /// task lands; on a partial branch it will be `NEWER_FORMAT {class: "additive"}`.
    #[allow(clippy::unnecessary_wraps)]
    pub fn writable(&self) -> Result<(), CoreError> {
        Ok(())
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
        let m = self.measurer.as_deref();
        self.pending.propose(tx_json, &self.project, self.rev, m)
    }

    /// Removes a queued tx (undone before it was sent) and recomputes the ones after it.
    pub fn withdraw(&mut self, tx_id: &str) -> Result<(), CoreError> {
        let m = self.measurer.as_deref();
        self.pending.withdraw(tx_id, &self.project, self.rev, m)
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

    /// What the sender transmits for `tx_id` (frozen once [`Session::mark_sent`]).
    pub fn send_form(&self, tx_id: &str) -> Result<SendForm, CoreError> {
        self.pending
            .send_form(tx_id, self.rev, self.generation.as_ref())
    }

    /// Freezes the send form of the head of the queue and returns it: the sender sends what this
    /// returned, and every retry sends those bytes ([`Session::send_form`] returns them too).
    pub fn mark_sent(&mut self, tx_id: &str) -> Result<SendForm, CoreError> {
        let m = self.measurer.as_deref();
        let g = self.generation.as_ref();
        self.pending.mark_sent(tx_id, &self.project, self.rev, g, m)
    }

    /// The server definitively refused the sent tx `tx_id` with `error`: it is dropped with what
    /// names its entities, and the rest are rebased without it. Errors: `NOT_FOUND` (not
    /// pending), `INVALID_REQUEST` (not sent).
    pub fn reject(&mut self, tx_id: &str, error: CoreError) -> Result<(), CoreError> {
        let m = self.measurer.as_deref();
        self.pending
            .reject(tx_id, error, &self.project, self.rev, m)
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

    /// The state frames show: the committed one with the drawn pending txs applied (the
    /// committed one itself while none is drawn).
    pub fn speculative(&self) -> &Project {
        self.pending.speculative().unwrap_or(&self.project)
    }

    /// [`state_hash`] of [`Session::speculative`].
    pub fn speculative_hash(&self) -> String {
        state_hash(self.speculative())
    }

    /// The frame plan of `timeline` at `t` (`eval_frame` with the session's measurer), pending
    /// txs included.
    pub fn frame(&self, timeline: &str, t: Rational) -> Result<FramePlan, CoreError> {
        eval_frame(self.speculative(), timeline, t, self.measurer.as_deref())
    }

    /// The audio plan of `timeline` over `[from, to)` (`eval_audio`), pending txs included.
    pub fn audio(
        &self,
        timeline: &str,
        from: Rational,
        to: Rational,
    ) -> Result<AudioPlan, CoreError> {
        eval_audio(self.speculative(), timeline, from, to)
    }

    /// The measurer captions are laid out with from now on; `None` leaves them unmeasured
    /// (`noMeasurer`). Task 5's fetched fonts arrive through [`Session::set_fonts`]. The pending
    /// txs are recomputed under it ([`Session::take_events`] says what changed).
    pub fn set_measurer(&mut self, m: Option<Box<dyn TextMeasurer>>) {
        self.measurer = m;
        let m = self.measurer.as_deref();
        self.pending.remeasure(&self.project, self.rev, m);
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

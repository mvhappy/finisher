//! The preview's copy of a branch (6F Task 4): the project `snapshot.get` returned, kept current
//! by the committed transactions `ops.subscribe` streams, and evaluated for frames and audio.
//!
//! - **Replay, never commit.** Each item goes through [`fin_core::apply_committed`], the replay the
//!   server itself runs over stored history (structural checks only, recorded bindings fixing
//!   every id), so the session's project is the server's state at that rev, byte for byte.
//! - **Revisions in order.** An item applies only at `rev + 1`; anything else is
//!   `REV_GAP {have, got}` and changes nothing, and the client re-snapshots.
//! - **The snapshot's `generation`** is kept as read, for the subscription that follows it.
//! - **Plans are `fin look`'s plans:** [`fin_core::eval::eval_frame`] and
//!   [`fin_core::eval::eval_audio`], hashed by [`plan_hash`] exactly as the look and render
//!   pipelines and the 4C corpus hash them. Without a measurer captions are unmeasured
//!   (`noMeasurer`), as natively; fonts arrive through [`Session::set_measurer`].

use fin_core::eval::{AudioPlan, FramePlan, eval_audio, eval_frame};
use fin_core::{CommittedTx, CoreError, Project, Rational, TextMeasurer, upcast_snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("project", &self.project.id)
            .field("rev", &self.rev)
            .field("generation", &self.generation)
            .field("measured", &self.measurer.is_some())
            .finish()
    }
}

/// `INVALID_FORMAT` for input that does not decode as `what`.
fn invalid(what: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::new("INVALID_FORMAT", format!("the {what} does not decode: {e}"))
        .with_details(json!({ "what": what, "reason": e.to_string() }))
        .with_fix(format!("pass the {what} exactly as the server sent it"))
}

impl Session {
    /// The session of `snapshot.get`'s answer: `project_json` (its `project`, read through the
    /// snapshot upcaster as the store reads its own), `rev`, and `generation_json` when the
    /// answer had one. Errors: `INVALID_FORMAT` (either document), and the upcaster's own.
    pub fn from_snapshot(
        project_json: &str,
        rev: u64,
        generation_json: Option<&str>,
    ) -> Result<Session, CoreError> {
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
        })
    }

    /// Applies one `ops.subscribe` item (a `CommittedTx`) and returns the new rev.
    ///
    /// Errors, each leaving the session as it was: `INVALID_FORMAT`; `REV_GAP {have, got}` when
    /// the item is not at `rev + 1` (re-snapshot); `REPLAY_FAILED` from
    /// [`fin_core::apply_committed`].
    pub fn apply(&mut self, committed_tx_json: &str) -> Result<u64, CoreError> {
        let c: CommittedTx =
            serde_json::from_str(committed_tx_json).map_err(|e| invalid("committed tx", e))?;
        if Some(c.rev) != self.rev.checked_add(1) {
            return Err(rev_gap(self.rev, c.rev));
        }
        let applied = fin_core::apply_committed(&self.project, &c.tx, &c.bindings)?;
        self.project = applied.project;
        self.rev = c.rev;
        Ok(self.rev)
    }

    /// The frame plan of `timeline` at `t` (`eval_frame` with the session's measurer).
    pub fn frame(&self, timeline: &str, t: Rational) -> Result<FramePlan, CoreError> {
        eval_frame(&self.project, timeline, t, self.measurer.as_deref())
    }

    /// The audio plan of `timeline` over `[from, to)` (`eval_audio`).
    pub fn audio(
        &self,
        timeline: &str,
        from: Rational,
        to: Rational,
    ) -> Result<AudioPlan, CoreError> {
        eval_audio(&self.project, timeline, from, to)
    }

    /// The measurer captions are laid out with from now on; `None` leaves them unmeasured
    /// (`noMeasurer`). Task 5's fetched fonts arrive here as a `fin_text::Measurer`.
    pub fn set_measurer(&mut self, m: Option<Box<dyn TextMeasurer>>) {
        self.measurer = m;
    }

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

/// [`plan_hash`] of a project: what the session and the server compare states by.
pub fn state_hash(p: &Project) -> String {
    plan_hash(p)
}

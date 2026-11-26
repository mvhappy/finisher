//! A context as `finisherd` sends it (raw ids from the request headers, Decision 23a), turned
//! into the journal's [`Ctx`]: ids keyed unless they are ULIDs, the author keyed. No napi
//! here: `commit_log` builds its contexts with it too, and the `commit_overhead` example
//! includes both files.

use fin_core::CoreError;
use fin_core::events::{Actor, ActorKind, BranchId, Ctx, MAX_RAW_ID, ProjectId};
use fin_store::WriteGuard;
use serde::Deserialize;
use serde_json::{Value, json};

/// A context as a server sends it: raw ids, which the journal keys (Decision 7).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RawCtx {
    pub(crate) project: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) tx_id: Option<String>,
    pub(crate) author: Option<String>,
    pub(crate) actor: Option<RawActor>,
}

/// An actor as `callMeta(headers)` gives it (`{kind, session?, call?}`, raw ids).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RawActor {
    kind: Option<String>,
    session: Option<String>,
    call: Option<String>,
}

/// The `metaJson` an engine call that writes takes (`{actor?, guard?, generations?}`:
/// `callMeta(headers)`, the chain's write guard and, from finisherd's registry, `generations:
/// true`). Only the actor is read here; the guard is read by [`guard_of_meta`], strictly.
#[derive(Debug, Default, Deserialize)]
struct RawMeta {
    #[serde(default)]
    actor: Option<RawActor>,
}

/// Whether a write's `metaJson` asks for its branches' generations with the answer
/// (`generations: true`; [`crate::generations`], NODE-6). Anything else, or no meta, does not.
pub(crate) fn generations_of_meta(meta_json: Option<&str>) -> bool {
    meta_json
        .and_then(|m| serde_json::from_str::<serde_json::Map<String, Value>>(m).ok())
        .is_some_and(|m| m.get("generations") == Some(&Value::Bool(true)))
}

/// The actor of a call's `metaJson`: `{kind: unknown}` when there is none or it does not
/// decode (a commit is never refused for its diagnostics).
pub(crate) fn actor_of_meta(meta_json: Option<&str>) -> RawActor {
    meta_json
        .and_then(|m| serde_json::from_str::<RawMeta>(m).ok())
        .and_then(|m| m.actor)
        .unwrap_or_default()
}

/// What a history call does with an item whose neighbours are both gone (owner decision of
/// 2026-11-09; `fin_core::rebase::placement`), from its `metaJson` actor (which finisherd
/// builds from the principal, `actorFor`): `user` (the console, a device, `fin` run by a user)
/// snaps it to the nearest boundary; `agent` (agent and MCP credentials, `fin` under an agent
/// session) and everything else (`unknown`, no meta, a meta that does not decode) refuses it,
/// so an automated caller is never relocated silently.
pub(crate) fn when_lost_of_meta(meta_json: Option<&str>) -> fin_core::rebase::placement::WhenLost {
    use fin_core::rebase::placement::WhenLost;
    match actor_of_meta(meta_json).kind.as_deref() {
        Some("user") => WhenLost::Snap,
        _ => WhenLost::Refuse,
    }
}

/// The write guard of a call's `metaJson` (`{actor?, guard?: WriteGuard}`; sub-project 5A
/// Decision 17): the default (no limit) without `metaJson` or without `guard`. Unlike the
/// actor, it is never guessed: a `metaJson` that is not a JSON object, or a `guard` that is
/// not a `WriteGuard` (`null` included), is `INVALID_OP` and the call writes nothing.
pub(crate) fn guard_of_meta(meta_json: Option<&str>) -> Result<WriteGuard, CoreError> {
    let Some(m) = meta_json else {
        return Ok(WriteGuard::default());
    };
    let invalid = |reason: String| {
        CoreError::new(
            "INVALID_OP",
            format!("the call's write guard does not decode: {reason}"),
        )
        .with_details(json!({ "field": "metaJson.guard", "reason": reason }))
        .with_fix(
            "send metaJson as {actor?, guard?: {denyBranches?: [branchId], allowBranches?: \
             [branchId]}} (WriteGuard in @finisher/core-types)",
        )
    };
    let meta = serde_json::from_str::<serde_json::Map<String, Value>>(m)
        .map_err(|e| invalid(format!("metaJson is not a JSON object: {e}")))?;
    match meta.get("guard") {
        None => Ok(WriteGuard::default()),
        Some(g) => WriteGuard::deserialize(g).map_err(|e| invalid(e.to_string())),
    }
}

/// The commit options of a `tx.commit` call's `metaJson` (`expectRev`, plan 7G Decision 6:
/// the head the tx was written against; `finisherd` copies the payload's field there; and
/// `seenGeneration {incarnation, n}`, arch D41: the generation the tx's `seenRev` was read at;
/// `activeOnly`, #639: refused on a merged branch, for the server's own file facts).
/// Absent: none. Malformed: `INVALID_OP` naming the field, and nothing is written.
pub(crate) fn commit_opts_of_meta(
    meta_json: Option<&str>,
) -> Result<fin_store::CommitOpts, CoreError> {
    let Some(m) = meta_json else {
        return Ok(fin_store::CommitOpts::default());
    };
    let meta = serde_json::from_str::<serde_json::Map<String, Value>>(m).map_err(|e| {
        CoreError::new("INVALID_OP", format!("metaJson is not a JSON object: {e}"))
            .with_details(json!({ "field": "metaJson" }))
    })?;
    let expect_rev = match meta.get("expectRev") {
        None => None,
        Some(v) => Some(v.as_u64().ok_or_else(|| {
            CoreError::new("INVALID_OP", "expectRev is not a revision number")
                .with_details(json!({ "field": "expectRev" }))
                .with_fix("send expectRev as the branch head's rev (a non-negative integer)")
        })?),
    };
    let seen_generation = match meta.get("seenGeneration") {
        None => None,
        Some(v) => Some(fin_store::Generation::deserialize(v).map_err(|e| {
            CoreError::new(
                "INVALID_OP",
                format!("seenGeneration is not a branch generation: {e}"),
            )
            .with_details(json!({ "field": "seenGeneration" }))
            .with_fix("send seenGeneration as the {incarnation, n} the seenRev was read at")
        })?),
    };
    let active_only = match meta.get("activeOnly") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| {
            CoreError::new("INVALID_OP", "activeOnly is not a boolean")
                .with_details(json!({ "field": "activeOnly" }))
                .with_fix("send activeOnly as true or false")
        })?,
    };
    Ok(fin_store::CommitOpts {
        expect_rev,
        seen_generation,
        active_only,
    })
}

pub(crate) fn event_invalid(m: impl Into<String>) -> CoreError {
    CoreError::new("EVENT_INVALID", m)
}

/// `raw` as the journal stores it: a project id lower-cased, a branch id as it is, txIds and
/// actor ids as `IdRef`s (a ULID kept, else keyed), the author keyed. An id over
/// [`MAX_RAW_ID`] bytes is dropped; an unknown actor kind is `unknown`.
pub(crate) fn ctx_of(j: &fin_journal::Journal, raw: RawCtx) -> Result<Ctx, CoreError> {
    let id = |s: Option<String>| {
        s.filter(|s| !s.is_empty() && s.len() <= MAX_RAW_ID)
            .and_then(|s| j.id_ref(&s))
    };
    let project = match raw.project {
        None => None,
        Some(p) => Some(
            ProjectId::parse(&p.to_ascii_lowercase())
                .ok_or_else(|| event_invalid("ctx.project is not a project id"))?,
        ),
    };
    let branch = match raw.branch {
        None => None,
        Some(b) => Some(
            BranchId::parse(&b).ok_or_else(|| event_invalid("ctx.branch is not a branch id"))?,
        ),
    };
    let actor = raw.actor.map(|a| Actor {
        kind: a
            .kind
            .and_then(|k| serde_json::from_value(Value::String(k)).ok())
            .unwrap_or(ActorKind::Unknown),
        session: id(a.session),
        call: id(a.call),
    });
    Ok(Ctx {
        project,
        branch,
        tx_id: id(raw.tx_id),
        author: raw.author.and_then(|a| j.hash(&a)),
        actor,
    })
}

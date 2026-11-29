//! `fin asset refresh <aN> | --all [--yes] [--keep] [--relink] [--undo] [--json]` (6E plan Task 28,
//! OD2a, OD2b): a person refreshes the originals that changed on disk. `fin` first asks the
//! server for `media.refresh {dryRun: true}` and lists each asset: what differs, whether it
//! would refresh on its own (and why not), and when `asset.update` refuses the file the notice
//! with its two actions (`--relink`, `--keep`). On a terminal it then asks; `--yes` skips the
//! question (a person's script), and without a terminal and without `--yes` it refuses
//! (`CONFIRMATION_REQUIRED {reason: noTerminal}`) rather than wait. Confirmed, it sends
//! `media.refresh` again with `expect`, each asset's new fingerprint as the dry run showed it
//! (the server refuses a file changed again since), and `action: keep` for `--keep`.
//!
//! - `--relink` (OD2d) imports each listed file as a new asset and repoints every item that
//!   showed the old one (`item.relink`, one commit): the dry run without `action`, the question,
//!   then `action: relink` with `expect`. Each new asset's id is printed (`relinkedTo.asset`).
//! - `--keep` runs the dry run without `action` (a keep is never a dry run), then sends `action:
//!   keep` with `expect`; `kept: false` (no vetted row to keep it on) is said as not saved.
//! - `--undo` (owner, 2026-11-28) reverts the asset's latest automatic refresh still in effect, as
//!   the person: the dry run (`action: undo, dryRun`) names the refresh, the question, then
//!   `action: undo` with `expect` (the record's fingerprint as shown, refused as `changed` if it
//!   moved). A second `--undo` goes one refresh further back; with none left the server's
//!   `INVALID_REQUEST {field: action, reason: nothingToUndo}` is the answer.
//! - An asset answered with `error` is listed and the command fails with that error's code (the
//!   other assets are still answered, and listed in its message).
//! - Under an agent's or an MCP client's credential `fin` refuses first (`SCOPE_DENIED {reason:
//!   agentSession}`, exit 7) and sends nothing; the server refuses them too.
//! - `--dry-run` lists only. The answer is `{kind, assets, lines}` (`planned`, `nothing` when no
//!   file can be refreshed, `refreshed`, `kept`; `asset_refresh_out.rs`); `--json` leaves out
//!   `lines`.

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::path::Path;

use clap::Args;
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::asset_refresh_out::{AssetRefreshKind as Kind, DIFFERS, plain};
use super::{Globals, target_branch};
use crate::backend::Backend;
use crate::follow::quote;
use crate::output::unavailable;

/// Refresh the assets whose files changed on disk, once a person confirms what changed.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshArgs {
    /// The asset whose file changed (or `--all`).
    #[arg(
        value_name = "aN",
        required_unless_present = "all",
        conflicts_with = "all"
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// Every asset of the branch whose file changed.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
    /// Go ahead without asking (a person's own script).
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yes: bool,
    /// Keep the old file: the new one is declined, never refreshed to on its own.
    #[arg(long, conflicts_with = "relink")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep: bool,
    /// Import the file as a new asset and repoint its clips.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub relink: bool,
    /// Undo the asset's latest automatic refresh: back to the file it held before.
    #[arg(long, conflicts_with_all = ["keep", "relink", "all"])]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undo: bool,
    /// Answer the assets alone, without the lines for a person.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json: bool,
}

/// Test hook: `FIN_TEST_TERMINAL` takes stdin for a terminal (a test types the answer).
const TERMINAL_ENV: &str = "FIN_TEST_TERMINAL";

pub fn run(backend: &dyn Backend, g: &Globals, a: &RefreshArgs) -> Result<Value, CoreError> {
    if let Some(kind) = credential_kind() {
        return Err(refused_to_agents(kind, a));
    }
    if backend.dry_run_only() {
        return Err(
            unavailable(json!({ "mode": "offline", "operation": "media.refresh" })).with_fix(
                "fin asset refresh probes the file on the server: start finisherd and run it again",
            ),
        );
    }
    let ask = !g.dry_run && !a.yes;
    if ask && !terminal() {
        return Err(confirmation("noTerminal", "fin asset refresh asks a person to confirm, and no terminal is attached")
            .with_fix("run it in a terminal to see what changed and confirm, pass --yes in a script of your own, or --dry-run to list only"));
    }
    let mut req = json!({ "branch": target_branch(backend, g)? });
    if a.undo {
        return undo(backend, g, a, req, ask);
    }
    match &a.asset {
        Some(asset) => req["asset"] = json!(asset),
        None => req["all"] = json!(true),
    }
    let mut dry = req.clone();
    dry["dryRun"] = json!(true);
    let listed = backend.project_call("media.refresh", dry)?;
    let assets = listed["assets"].as_array().cloned().unwrap_or_default();
    // A refused file is taken only by an action that answers its refusal: `--keep` always, and
    // `--relink` where the server offers it (re-check B1: not for a template, a LUT or a matte).
    let offers = |x: &Value, act: &str| {
        x["refusal"]["actions"]
            .as_array()
            .is_some_and(|v| v.iter().any(|v| v == act))
    };
    let can = |x: &&Value| {
        x["to"].is_string()
            && (x.get("refusal").is_none() || a.keep || (a.relink && offers(x, "relink")))
    };
    // Only what the person is asked about is confirmed (review 1): a refused asset is never sent,
    // so it cannot pass between the question and the call (OD2b: nothing changes unasked).
    let expect: Vec<Value> = assets
        .iter()
        .filter(can)
        .filter_map(|x| Some(json!({ "asset": x["asset"], "fingerprint": x["to"].as_str()? })))
        .collect();
    let count = assets.iter().filter(can).count();
    let shown = || assets.iter().map(listed_line).collect::<Vec<_>>();
    if g.dry_run || count == 0 {
        let kind = if g.dry_run {
            Kind::Planned
        } else {
            Kind::Nothing
        };
        let lines = shown();
        errored(&[&listed], &lines)?;
        return Ok(answer(a, kind, listed, lines));
    }
    if ask {
        let noun = if count == 1 { "asset" } else { "assets" };
        let question = if a.keep {
            format!("Keep the old file of {count} {noun}? [y/N] ")
        } else if a.relink {
            format!(
                "Import the new file of {count} {noun} as a new asset and relink its items? [y/N] "
            )
        } else {
            format!("Refresh {count} {noun}? [y/N] ")
        };
        if !confirmed(&shown(), &question) {
            return Err(
                confirmation("cancelled", "you did not answer y, so nothing was changed")
                    .with_fix("run fin asset refresh again and answer y to go ahead"),
            );
        }
    }
    req["expect"] = json!(expect);
    if a.keep {
        req["action"] = json!("keep");
    } else if a.relink {
        req["action"] = json!("relink");
    }
    let done = backend.project_call("media.refresh", req)?;
    let lines: Vec<String> = done["assets"]
        .as_array()
        .map(|v| v.iter().map(done_line).collect())
        .unwrap_or_default();
    errored(&[&listed, &done], &lines)?;
    Ok(answer(
        a,
        if a.keep {
            Kind::Kept
        } else if a.relink {
            Kind::Relinked
        } else {
            Kind::Refreshed
        },
        done,
        lines,
    ))
}

/// `--undo` (module docs): the dry run names the refresh, the person confirms, then it is undone.
fn undo(
    backend: &dyn Backend,
    g: &Globals,
    a: &RefreshArgs,
    mut req: Value,
    ask: bool,
) -> Result<Value, CoreError> {
    let asset = a.asset.clone().unwrap_or_default();
    req["asset"] = json!(asset);
    req["action"] = json!("undo");
    let mut dry = req.clone();
    dry["dryRun"] = json!(true);
    let listed = backend.project_call("media.refresh", dry)?;
    let first = &listed["assets"][0];
    let tx = plain(&first["refreshUndone"]["refreshTxId"]);
    let line = format!(
        "{}: its automatic refresh {tx} goes back to the file it held before; the file on disk now is not refreshed to again",
        quote(&asset)
    );
    if g.dry_run {
        return Ok(answer(a, Kind::Planned, listed, vec![line]));
    }
    if ask
        && !confirmed(
            std::slice::from_ref(&line),
            &format!("Undo the refresh {tx} of {}? [y/N] ", quote(&asset)),
        )
    {
        return Err(
            confirmation("cancelled", "you did not answer y, so nothing was changed")
                .with_fix("run fin asset refresh --undo again and answer y to go ahead"),
        );
    }
    // What the person confirmed: the record's fingerprint and the refresh the dry run showed.
    req["expect"] = json!([{
        "asset": asset,
        "fingerprint": first["fingerprint"],
        "refreshTxId": first["refreshUndone"]["refreshTxId"],
    }]);
    let done = backend.project_call("media.refresh", req)?;
    let rev = plain(&done["assets"][0]["refreshUndone"]["rev"]);
    let lines = vec![format!(
        "{}: the refresh {tx} is undone (rev {rev}); the file on disk now is not refreshed to again",
        quote(&asset)
    )];
    Ok(answer(a, Kind::Undone, done, lines))
}

fn answer(a: &RefreshArgs, kind: Kind, rpc: Value, lines: Vec<String>) -> Value {
    super::asset_refresh_out::document(kind, &rpc, lines, a.json)
}

/// The kind of the credential `FIN_CREDENTIAL` names (`agent`, `mcp`): a person's `fin` has none.
fn credential_kind() -> Option<&'static str> {
    let file = std::env::var_os(crate::auth::CREDENTIAL_ENV).filter(|v| !v.is_empty())?;
    let cred = crate::auth::read_credential(&crate::paths::resolve(Path::new(&file))).ok()??;
    Some(cred.kind.as_str())
}

fn refused_to_agents(kind: &str, a: &RefreshArgs) -> CoreError {
    let fix = match &a.asset {
        Some(asset) => format!(
            "ask a person to run `fin asset refresh {}` (or `--all`)",
            quote(asset)
        ),
        None => "ask a person to run `fin asset refresh --all`".to_string(),
    };
    CoreError::new(
        "SCOPE_DENIED",
        "fin asset refresh is a person's: an agent session or an MCP client cannot confirm it",
    )
    .with_details(json!({ "tag": "media.refresh", "scopes": [], "principal": kind, "reason": "agentSession" }))
    .with_fix(fix)
}

fn confirmation(reason: &str, message: &str) -> CoreError {
    CoreError::new("CONFIRMATION_REQUIRED", message)
        .with_details(json!({ "tag": "media.refresh", "reason": reason }))
}

fn terminal() -> bool {
    std::io::stdin().is_terminal() || crate::backend::test_hook(TERMINAL_ENV).is_some()
}

/// Shows `lines` and `question` on stderr and reads the answer: `y` or `yes` goes ahead.
fn confirmed(lines: &[String], question: &str) -> bool {
    let mut err = std::io::stderr().lock();
    for l in lines {
        let _ = writeln!(err, "{l}");
    }
    let _ = write!(err, "{question}");
    let _ = err.flush();
    let mut answer = String::new();
    if std::io::stdin().lock().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

fn differs(x: &Value) -> String {
    super::asset_refresh_out::differs_of(x)
        .into_iter()
        .map(|(key, from, to)| {
            let name = DIFFERS
                .iter()
                .find(|(k, _)| *k == key)
                .map_or(key.as_str(), |(_, n)| *n);
            format!("{name} {from} → {to}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The refusal's notice and what a person may do about it.
fn notice(asset: &str, refused: &Value) -> String {
    let id = quote(asset);
    let actions: Vec<String> = refused["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|act| match act {
            "relink" => format!(
                "`fin asset refresh {id} --relink` imports it as a new asset and repoints its clips"
            ),
            "keep" => format!("`fin asset refresh {id} --keep` keeps the old file"),
            other => format!("`fin asset refresh {id} --{other}`"),
        })
        .collect();
    let notice = refused["notice"]
        .as_str()
        .unwrap_or("asset.update refuses the new file");
    format!("{notice}: nothing is refreshed; {}", actions.join(", or "))
}

/// A dry run's line for one asset.
fn listed_line(x: &Value) -> String {
    let asset = x["asset"].as_str().unwrap_or("?");
    if x["unchanged"] == true {
        return format!("{asset}: unchanged");
    }
    if let Some(e) = x.get("error") {
        return error_line(asset, e);
    }
    if !x["to"].is_string() {
        return format!("{asset}: its file could not be read");
    }
    let what = differs(x);
    let mut line = if what.is_empty() {
        format!("{asset}: its file changed on disk")
    } else {
        format!("{asset}: its file changed on disk ({what})")
    };
    if let Some(r) = x.get("refusal") {
        line.push_str(&format!("; {}", notice(asset, r)));
    } else if x["auto"] == true {
        line.push_str("; it refreshes on its own");
    } else {
        let why = reasons(x);
        if !why.is_empty() {
            line.push_str(&format!("; it needs a person ({why})"));
        }
    }
    line
}

/// A real call's line for one asset.
fn done_line(x: &Value) -> String {
    let asset = x["asset"].as_str().unwrap_or("?");
    if let Some(e) = x.get("error") {
        return error_line(asset, e);
    }
    if let Some(r) = x.get("refreshed") {
        return format!("{asset}: refreshed (rev {})", plain(&r["rev"]));
    }
    if let Some(r) = x.get("relinkedTo") {
        let n = r["items"].as_array().map_or(0, Vec::len);
        return format!(
            "{asset}: its new file is asset {} now, and {n} item{} show{} it (rev {})",
            plain(&r["asset"]),
            if n == 1 { "" } else { "s" },
            if n == 1 { "s" } else { "" },
            plain(&r["rev"])
        );
    }
    if x["kept"] == true {
        return format!("{asset}: the old file is kept; the new one is not offered again");
    }
    if x["kept"] == false {
        return format!(
            "{asset}: the keep was not saved ({}): the new file is offered again next time",
            reasons(x)
        );
    }
    if x["changed"] == true {
        return format!(
            "{asset}: its file changed again, so nothing is refreshed; run fin asset refresh {} again",
            quote(asset)
        );
    }
    if let Some(r) = x.get("refusal") {
        return format!("{asset}: {}", notice(asset, r));
    }
    format!("{asset}: unchanged")
}

fn error_line(asset: &str, e: &Value) -> String {
    format!(
        "{asset}: {} ({})",
        e["message"].as_str().unwrap_or("it could not be refreshed"),
        e["code"].as_str().unwrap_or("INTERNAL")
    )
}

/// The reasons of an answer, comma-separated (`noVettedRow`).
fn reasons(x: &Value) -> String {
    super::asset_refresh_out::needs(x).join(", ")
}

/// The first asset any of `answers` came back with an `error` for, as this command's error (its
/// code and details, so its exit), the lines of every asset in its message: the others were
/// answered. A file that changed again during the call is refused as one that changed before it
/// (`INVALID_REQUEST {field: expect, reason: changed}`, review 4).
fn errored(answers: &[&Value], lines: &[String]) -> Result<(), CoreError> {
    let all = || {
        answers
            .iter()
            .flat_map(|r| r["assets"].as_array().into_iter().flatten())
    };
    if let Some(x) = all().find(|x| x["changed"] == true) {
        let asset = x["asset"].as_str().unwrap_or("?");
        return Err(CoreError::new(
            "INVALID_REQUEST",
            format!(
                "the file of asset {asset} changed again during the refresh: {}",
                lines.join("; ")
            ),
        )
        .with_details(json!({ "field": "expect", "reason": "changed", "asset": asset }))
        .with_fix(format!(
            "run fin asset refresh {} again and confirm what it lists now",
            quote(asset)
        )));
    }
    let Some(x) = all().find(|x| x.get("error").is_some()) else {
        return Ok(());
    };
    let (asset, e) = (x["asset"].as_str().unwrap_or("?"), &x["error"]);
    let mut err = CoreError::new("INTERNAL", format!("{}: {}", error_line(asset, e), lines.join("; ")))
        .with_fix(format!(
            "fix what stops asset {asset}, then run fin asset refresh --dry-run to see where each asset stands"
        ));
    if let Some(code) = e["code"].as_str() {
        err.code = code.to_string();
    }
    // The asset's own details (review 2): a code whose catalogue row needs some has them.
    if let Some(d) = e.get("details").filter(|d| d.is_object()) {
        err = err.with_details(d.clone());
    }
    Err(err)
}

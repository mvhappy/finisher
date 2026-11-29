//! `fin asset refresh`'s answer (6E plan Task 28): `media.refresh`'s assets in `fin`'s own typed
//! document (agent spec §11.2's output conventions), read from the server's answer
//! (`packages/contracts/src/media-refresh.ts`). What differs is a list of `{what, from, to}`, each
//! value as a person reads it; the reasons an asset does not refresh on its own are `needs`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// `fin asset refresh`: `{kind, assets, lines}` (`--json`: without `lines`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshOutput {
    pub kind: AssetRefreshKind,
    pub assets: Vec<AssetRefreshItem>,
    /// One line per asset, for a person (left out with `--json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AssetRefreshKind {
    /// `--dry-run`: listed only.
    Planned,
    /// No listed file can be refreshed (unchanged, or refused): nothing asked or sent.
    Nothing,
    Refreshed,
    Kept,
    /// `--relink`: each file is a new asset, and the items that showed the old one show it.
    Relinked,
    /// `--undo`: the asset's latest automatic refresh is undone, by the person.
    Undone,
}

/// One asset of the answer.
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshItem {
    pub asset: String,
    /// The record's fingerprint.
    pub fingerprint: String,
    /// The file's fingerprint now (what a confirmed call names in `expect`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// What differs between the record and the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differs: Vec<AssetRefreshDiff>,
    /// Whether it would refresh on its own (a dry run).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<bool>,
    /// Why it does not refresh on its own, or why a keep was not saved (`noVettedRow`, …).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// `asset.update` refuses the file (OD2b): nothing is committed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<AssetRefreshRefusal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refreshed: Option<AssetRefreshCommit>,
    /// `--relink`: the new asset, the commit and the items repointed (their ids kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relinked_to: Option<AssetRefreshRelink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unchanged: Option<bool>,
    /// `--keep`: the new file is declined (`false`: not saved, `needs` says why).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<bool>,
    /// `--undo`: the refresh taken back and the record that undid it (absent in a dry run); `to`
    /// is the fingerprint the asset goes back to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_undone: Option<AssetRefreshUndone>,
    /// The file changed again during the call: nothing committed for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<bool>,
    /// This asset could not be read or refreshed; the others are answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<AssetRefreshError>,
}

/// One difference, each side as a person reads it (`10 → 12`, `320x180`, `video, audio`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshDiff {
    /// `duration`, `frameRate`, `size`, `streams`, `channels` or `sampleRate`.
    pub what: String,
    pub from: String,
    pub to: String,
}

/// `asset.update`'s refusal: its `code` and `reason`, the notice (`message`), the refusal's
/// `details`, and what a person may do (`relink`, `keep`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshRefusal {
    pub code: String,
    pub message: String,
    pub reason: String,
    pub actions: Vec<String>,
    /// `tooShort`: the clips past the new file's end, the length they need and the file's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<String>,
    /// `layoutChanged`: `dimensions`, `rotation` or `channelLayout`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshCommit {
    pub tx_id: String,
    pub rev: u64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshRelink {
    /// The new asset's id.
    pub asset: String,
    pub tx_id: String,
    pub rev: u64,
    pub items: Vec<String>,
}

/// `--undo`: the automatic refresh taken back, and the person's record that undid it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshUndone {
    pub refresh_tx_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetRefreshError {
    pub code: String,
    pub message: String,
}

/// A value as a person reads it: a string bare, a picture size `WxH`, a list comma-separated,
/// nothing as `none`.
pub(super) fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "none".to_string(),
        Value::Array(a) => a.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Object(m) if m.contains_key("width") && m.contains_key("height") => {
            format!("{}x{}", plain(&m["width"]), plain(&m["height"]))
        }
        other => other.to_string(),
    }
}

/// The keys of `differs` in the order they are listed.
pub(super) const DIFFERS: &[(&str, &str)] = &[
    ("duration", "duration"),
    ("frameRate", "frame rate"),
    ("size", "picture size"),
    ("streams", "streams"),
    ("channels", "channels"),
    ("sampleRate", "sample rate"),
];

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn flag(v: &Value) -> Option<bool> {
    v.as_bool()
}

/// One asset of `media.refresh`'s answer in this document's shape.
fn item(x: &Value) -> AssetRefreshItem {
    let differs = differs_of(x)
        .into_iter()
        .map(|(what, from, to)| AssetRefreshDiff { what, from, to })
        .collect();
    let refusal = x.get("refusal").map(|r| AssetRefreshRefusal {
        code: text(&r["code"]).unwrap_or_default(),
        message: text(&r["notice"]).unwrap_or_default(),
        reason: text(&r["reason"]).unwrap_or_default(),
        actions: strings(&r["actions"]),
        items: strings(&r["items"]),
        needed: text(&r["needed"]),
        got: text(&r["got"]),
        what: text(&r["what"]),
        from: text(&r["from"]),
        to: text(&r["to"]),
    });
    AssetRefreshItem {
        asset: text(&x["asset"]).unwrap_or_default(),
        fingerprint: text(&x["fingerprint"]).unwrap_or_default(),
        to: text(&x["to"]),
        differs,
        auto: flag(&x["auto"]),
        needs: needs(x),
        refusal,
        refreshed: x.get("refreshed").map(|r| AssetRefreshCommit {
            tx_id: text(&r["txId"]).unwrap_or_default(),
            rev: r["rev"].as_u64().unwrap_or_default(),
        }),
        relinked_to: x.get("relinkedTo").map(|r| AssetRefreshRelink {
            asset: text(&r["asset"]).unwrap_or_default(),
            tx_id: text(&r["txId"]).unwrap_or_default(),
            rev: r["rev"].as_u64().unwrap_or_default(),
            items: strings(&r["items"]),
        }),
        unchanged: flag(&x["unchanged"]),
        kept: flag(&x["kept"]),
        refresh_undone: x.get("refreshUndone").map(|u| AssetRefreshUndone {
            refresh_tx_id: text(&u["refreshTxId"]).unwrap_or_default(),
            tx_id: text(&u["txId"]),
            rev: u["rev"].as_u64(),
        }),
        changed: flag(&x["changed"]),
        error: x.get("error").map(|e| AssetRefreshError {
            code: text(&e["code"]).unwrap_or_else(|| "INTERNAL".into()),
            message: text(&e["message"]).unwrap_or_default(),
        }),
    }
}

/// The reason codes of an answer's `holds` (`noVettedRow`, …).
pub(super) fn needs(x: &Value) -> Vec<String> {
    x["holds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| text(&r["reason"]))
        .collect()
}

/// The strings of an array (anything else: none).
fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(text)
        .collect()
}

/// An answer's `differs` (`[{what, from, to}]`, each side text), in `DIFFERS`' order.
pub(super) fn differs_of(x: &Value) -> Vec<(String, String, String)> {
    let listed = x["differs"].as_array().cloned().unwrap_or_default();
    DIFFERS
        .iter()
        .filter_map(|(key, _)| {
            let d = listed.iter().find(|d| d["what"] == *key)?;
            Some((key.to_string(), plain(&d["from"]), plain(&d["to"])))
        })
        .collect()
}

/// The document for `rpc`'s assets (`lines` left out with `json`).
pub(super) fn document(
    kind: AssetRefreshKind,
    rpc: &Value,
    lines: Vec<String>,
    json: bool,
) -> Value {
    let out = AssetRefreshOutput {
        kind,
        assets: rpc["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .map(item)
            .collect(),
        lines: (!json).then_some(lines),
    };
    serde_json::to_value(out).unwrap_or_else(|_| json!({}))
}

/// An asset the server refreshed on its own (its file changed on disk): when (Unix ms) and the
/// record's txId, by `system:refresh` (`fin undo` does not reach it: it is not the person's).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefreshedRow {
    pub asset: String,
    pub refreshed_at: crate::registry_output::UnixMs,
    pub tx_id: String,
}

/// The server status's `autoRefreshed` written on branch id `branch`, as [`RefreshedRow`]s.
pub fn refreshed_rows(st: &Value, branch: &str) -> Vec<Value> {
    let on = |r: &&Value| r["branch"] == json!(branch);
    let row = |r: &Value| json!({ "asset": r["asset"], "refreshedAt": r["refreshedAt"], "txId": r["txId"] });
    let rows = st["autoRefreshed"].as_array().into_iter().flatten();
    rows.filter(on).map(row).collect()
}

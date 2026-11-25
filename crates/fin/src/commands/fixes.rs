//! Fix texts in `fin` terms for the edit refusals whose core fix names ops (`item.split`,
//! `item.unlink`, `compose::overwrite`): what to run next, with the ids from the error's
//! details (plan 4C Task 23). Other errors keep the core's fix. A write refused by its
//! `seenRev` names who changed what ([`seen_conflict`], arch D41).

use fin_core::CoreError;
use fin_core::rebase::reasons::{CHANGED_SINCE_SEEN, MOVED_SINCE_SEEN, SEEN_TOO_OLD};
use serde_json::{Value, json};

fn s<'v>(d: &'v Value, key: &str) -> &'v str {
    d.get(key).and_then(Value::as_str).unwrap_or("<id>")
}

pub fn for_cli(e: CoreError) -> CoreError {
    let d = &e.details;
    let fix = match e.code.as_str() {
        "OVERWRITE_SPLITS_ITEM" => format!(
            "split item {} first (fin item split {} --at <time>), then repeat; fin clip insert, \
             image insert and graphic insert split for you",
            s(d, "item"),
            s(d, "item")
        ),
        "NOT_ADJACENT" if d.get("between").is_some() => {
            "a transition needs two touching items: --between <out> <in>, where <in> starts at \
             <out>'s end (fin view shows the cuts)"
                .to_string()
        }
        "NOT_ADJACENT" if d.get("neighbour").is_some() => format!(
            "item {} and {} do not touch: slide an item only against touching neighbours, or \
             move it (fin item move)",
            s(d, "item"),
            s(d, "neighbour")
        ),
        "NOT_ADJACENT" => format!(
            "no item touches that edge of {}: trim with --mode ripple or --mode overwrite, or \
             roll an edge at a cut",
            s(d, "item")
        ),
        "LINK_LEGS_OVERLAP" => {
            let items = d.get("items").map(Value::to_string).unwrap_or_default();
            format!(
                "linked items {items} would land on one track ({}): move to another --track, or \
                 fin item unlink {} and move them one by one",
                s(d, "track"),
                d.pointer("/items/0")
                    .and_then(Value::as_str)
                    .unwrap_or("<item>")
            )
        }
        "ALREADY_LINKED" => format!(
            "item {} is in link group {}: fin item unlink {} first",
            s(d, "item"),
            s(d, "link"),
            s(d, "link")
        ),
        "TRANSITION_NO_HANDLES" => format!(
            "item {} has too little source past the cut: use a shorter --dur, or trim the items \
             (fin item trim) to leave source there",
            s(d, "item")
        ),
        "TRANSITION_EXISTS" => format!(
            "fin transition set updates transition {}; fin transition remove {} takes it off",
            s(d, "transition"),
            s(d, "transition")
        ),
        "MOVE_INTO_ITSELF" => format!(
            "move item {} to a time outside it, or with --mode overwrite",
            s(d, "item")
        ),
        "SLIDE_BLOCKED" => format!(
            "slide item {} by less, or toward a touching neighbour (fin view shows the gaps)",
            s(d, "item")
        ),
        "TRACK_LOCKED" => format!(
            "unlock it first: fin track set {} lock false",
            s(d, "track")
        ),
        "TRACK_NOT_EMPTY" => format!(
            "fin track remove {} --with-items also removes its items, or delete them first",
            s(d, "track")
        ),
        "BIN_NOT_EMPTY" => format!(
            "empty bin {} first: fin asset move <a> (to the top level) and fin bin move <b>",
            s(d, "bin")
        ),
        _ => return e,
    };
    e.with_fix(fix)
}

/// [`seen_conflict_then`] for an edit: "send the edit again".
pub fn seen_conflict(e: CoreError) -> CoreError {
    seen_conflict_then(e, "send the edit again")
}

/// A refusal of a write judged from its `seenRev` (arch D41, #303; plan Task 8 point 4), with
/// `again` (what to do after reading) in its fix:
/// - `CONFLICT`: the fix names the author of the first conflict's record and says to read the
///   branch, and `details.lines` has a line per conflict naming a record: its op, the record's
///   rev and author, and each change of it that met the write. No retry is made: the author has
///   to look.
/// - `HISTORY_REWOUND` with `details.seenRev` (the cursor's, not the base's): the fix says which
///   reads move the cursor (`Mark::Sees` rows; `fin log` or `branch ls` do not).
///
/// Any other error unchanged.
pub fn seen_conflict_then(mut e: CoreError, again: &str) -> CoreError {
    if e.code == "HISTORY_REWOUND"
        && let Some(rev) = e.details.get("seenRev").and_then(Value::as_u64)
    {
        return e.with_fix(format!(
            "your last read of the branch (rev {rev}) was before it was rebuilt or rewound: run \
             fin view or fin status, then {again}"
        ));
    }
    let reason = e
        .details
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("");
    if e.code != "CONFLICT"
        || ![CHANGED_SINCE_SEEN, MOVED_SINCE_SEEN, SEEN_TOO_OLD].contains(&reason)
    {
        return e;
    }
    let conflicts = e.details["conflicts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let who = conflicts
        .first()
        .and_then(|c| c.pointer("/details/since/author"))
        .and_then(Value::as_str)
        .unwrap_or("another author");
    let fix = match reason {
        CHANGED_SINCE_SEEN => format!(
            "{who} changed it since you last read the branch (details.lines); read the branch \
             (fin view) and {again}"
        ),
        MOVED_SINCE_SEEN => format!(
            "{who} moved what it names since you last read the branch (details.lines); read the \
             branch (fin view) and {again}"
        ),
        _ => format!(
            "the branch was read too long ago: read the branch again (fin view) and {again}"
        ),
    };
    let lines: Vec<String> = conflicts.iter().filter_map(conflict_line).collect();
    if !lines.is_empty() {
        e.details["lines"] = json!(lines);
    }
    e.with_fix(fix)
}

/// `op 0: rev 6 by agent:editor:s2 (fin log 01tx6): updated item c1 (end)`.
fn conflict_line(c: &Value) -> Option<String> {
    let since = c.pointer("/details/since")?;
    let mut what: Vec<String> = (since["changes"].as_array().into_iter().flatten())
        .map(|ch| {
            let mut w = format!("{} {} {}", s(ch, "change"), s(ch, "kind"), s(ch, "id"));
            if let Some(more) = ch
                .get("edge")
                .or_else(|| ch.get("path"))
                .and_then(Value::as_str)
            {
                w.push_str(&format!(" ({more})"));
            }
            w
        })
        .collect();
    what.extend(
        (since["shifts"].as_array().into_iter().flatten()).map(|sh| {
            format!(
                "shifted track {} from {} by {}",
                s(sh, "track"),
                s(sh, "from"),
                s(sh, "by")
            )
        }),
    );
    let what = if what.is_empty() {
        "committed".to_string()
    } else {
        what.join(", ")
    };
    let log = c["againstTx"]
        .as_str()
        .map(|t| format!(" (fin log {t})"))
        .unwrap_or_default();
    Some(format!(
        "op {}: rev {} by {}{log}: {what}",
        c["opIndex"],
        since["rev"],
        since["author"].as_str().unwrap_or("?")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn edit_refusals_get_fin_fixes_with_their_ids() {
        let cases = [
            (
                "OVERWRITE_SPLITS_ITEM",
                json!({ "item": "c3" }),
                "fin item split c3",
            ),
            (
                "NOT_ADJACENT",
                json!({ "track": "t1", "between": ["c1", "c3"] }),
                "--between",
            ),
            ("NOT_ADJACENT", json!({ "item": "c1" }), "--mode ripple"),
            (
                "LINK_LEGS_OVERLAP",
                json!({ "items": ["c1", "c2"], "track": "t2" }),
                "fin item unlink c1",
            ),
            (
                "ALREADY_LINKED",
                json!({ "item": "c1", "link": "lk1" }),
                "fin item unlink lk1",
            ),
            (
                "TRANSITION_NO_HANDLES",
                json!({ "item": "c1" }),
                "shorter --dur",
            ),
            (
                "TRANSITION_EXISTS",
                json!({ "transition": "tr1" }),
                "fin transition remove tr1",
            ),
            (
                "TRACK_LOCKED",
                json!({ "track": "t1" }),
                "fin track set t1 lock false",
            ),
            (
                "NOT_ADJACENT",
                json!({ "item": "c1", "neighbour": "c2" }),
                "fin item move",
            ),
            (
                "SLIDE_BLOCKED",
                json!({ "item": "c1" }),
                "slide item c1 by less",
            ),
            ("TRACK_NOT_EMPTY", json!({ "track": "t1" }), "--with-items"),
            ("BIN_NOT_EMPTY", json!({ "bin": "b1" }), "fin bin move"),
        ];
        for (code, details, want) in cases {
            let e = CoreError::new(code, "x")
                .with_details(details)
                .with_fix("core fix");
            let fix = for_cli(e).fix.unwrap();
            assert!(fix.contains(want), "{code}: {fix}");
        }
        let other = CoreError::new("CLIP_OVERLAP", "x").with_fix("core fix");
        assert_eq!(for_cli(other).fix.as_deref(), Some("core fix"));
    }

    #[test]
    fn a_seen_refusal_names_the_author_the_rev_and_each_change() {
        let since = json!({ "rev": 6, "author": "agent:editor:s2",
            "changes": [{ "kind": "item", "id": "c1", "change": "updated", "op": 0, "edge": "end" }],
            "shifts": [{ "track": "t1", "from": "4", "by": "-1", "op": 0 }] });
        let conflict = |reason: &str| {
            json!({ "txId": "01me", "opIndex": 0, "reason": reason,
            "againstTx": "01tx6", "fix": "core", "details": { "since": since } })
        };
        for (reason, says) in [
            ("CHANGED_SINCE_SEEN", "agent:editor:s2 changed it"),
            ("MOVED_SINCE_SEEN", "agent:editor:s2 moved what it names"),
        ] {
            let e = CoreError::new("CONFLICT", "x")
                .with_details(json!({ "reason": reason, "conflicts": [conflict(reason)] }))
                .with_fix("core");
            let e = seen_conflict(e);
            let fix = e.fix.unwrap();
            assert!(fix.contains(says) && fix.contains("fin view"), "{fix}");
            assert_eq!(
                e.details["lines"],
                json!([
                    "op 0: rev 6 by agent:editor:s2 (fin log 01tx6): updated item c1 (end), \
                        shifted track t1 from 4 by -1"
                ])
            );
        }
        let old = CoreError::new("CONFLICT", "x").with_details(json!({ "reason": "SEEN_TOO_OLD",
            "conflicts": [{ "txId": "01me", "opIndex": 0, "reason": "SEEN_TOO_OLD" }] }));
        let old = seen_conflict(old);
        assert!(old.fix.unwrap().contains("fin view"));
        assert!(old.details.get("lines").is_none());
        // A rebase's own conflict keeps the core's fix.
        let other = CoreError::new("CONFLICT", "x")
            .with_details(json!({ "reason": "SAME_EDGE", "conflicts": [] }))
            .with_fix("core");
        assert_eq!(seen_conflict(other).fix.as_deref(), Some("core"));
    }
}

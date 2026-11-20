//! `fin context` and `fin budget` (plan 7G Task 6, Decision 15) against a real `finisherd`
//! (`support::agent_host`): a session sees its own project, branch, session, budget, cards,
//! children and notes in at most 800 tokens (bytes ÷ 4), cut by whole entries with counts; a
//! person sees the project, the default branch and the tries; `fin budget` prints exactly the
//! ledger's kinds and the run's call caps (no render minutes, OD10). Both are reads: `--dry-run`
//! changes nothing, `--idem-key` is the flag guard's `USAGE`.

mod support;

use std::collections::BTreeSet;

use serde_json::{Value, json};
use support::agent_host::AgentHost;
use support::{assert_error, ok};

const KINDS: &[&str] = &["tokens", "moneyMicros", "wallMs", "modelCalls", "toolCalls"];

/// The object's keys, sorted (`fin` prints them sorted anyway).
fn keys(v: &Value) -> Vec<String> {
    v.as_object().unwrap().keys().cloned().collect()
}

fn kinds() -> Vec<String> {
    let mut k: Vec<String> = KINDS.iter().map(|s| s.to_string()).collect();
    k.sort();
    k
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn context_for_session() {
    let Some(host) = AgentHost::start("context_for_session") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open(&project, "draft");
    let kid = host.open_child(&project, &s, "fixer");
    let ws = host.workspace(&dir, &s);
    host.request(json!({ "op": "ask", "sessionId": s.id, "command": "checkpoint" }));
    let asked = host.agent(&s, &ws, &["checkpoint", "c1"]);
    assert_error(&asked, 8, "APPROVAL_PENDING");
    let card = asked.json["error"]["details"]["approval"].clone();

    let run = host.agent(&s, &ws, &["context"]);
    assert!(
        run.stdout.len().div_ceil(4) <= 800,
        "{} bytes",
        run.stdout.len()
    );
    let c = ok(run);
    assert_eq!(
        c["project"],
        json!({ "id": project, "name": "Film" }),
        "{c}"
    );
    let root = s.root.clone().unwrap();
    let views = ok(host.fin(&dir, &["branch", "ls"]));
    let view = views["branches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == json!(root))
        .cloned()
        .unwrap();
    assert_eq!(c["branch"]["name"], view["display"], "{c}");
    assert_eq!(c["branch"]["head"], view["head"], "{c}");
    assert_eq!(c["session"]["id"], s.id.as_str());
    assert_eq!(c["session"]["mode"], "draft");
    assert_eq!(c["session"]["role"], "editor");
    assert_eq!(c["session"]["harness"], "builtin");
    assert!(c["session"]["model"].is_string(), "{c}");
    assert_eq!(keys(&c["budget"]), kinds(), "{c}");
    assert_eq!(c["approvals"]["open"], 1, "{c}");
    assert_eq!(c["approvals"]["newest"][0]["id"], card, "{c}");
    assert_eq!(c["approvals"]["newest"][0]["command"], "checkpoint", "{c}");
    assert_eq!(c["children"]["count"], 1, "{c}");
    assert_eq!(c["children"]["newest"][0]["id"], kid.id.as_str(), "{c}");
    assert_eq!(c["children"]["newest"][0]["role"], "fixer", "{c}");
    assert_eq!(c["notes"], json!({ "count": 0, "newest": [] }), "{c}");
    assert_eq!(c["tries"], json!([]), "{c}");
    assert!(c.get("truncated").is_none(), "{c}");
}

#[test]
fn context_for_person() {
    let Some(host) = AgentHost::start("context_for_person") else {
        return;
    };
    let (dir, project) = host.project();
    let c = ok(host.fin(&dir, &["context"]));
    assert_eq!(keys(&c), ["branch", "project", "tries"], "{c}");
    assert_eq!(c["project"], json!({ "id": project, "name": "Film" }));
    assert_eq!(c["branch"]["name"], "main");
    assert_eq!(c["tries"], json!([]));
    // A `fin try` moves the person's default: the context follows `fin-config.json`.
    let t = ok(host.fin(&dir, &["try", "idea"]));
    let tried = t["branch"]["display"].as_str().unwrap().to_string();
    let c = ok(host.fin(&dir, &["context"]));
    assert_eq!(c["branch"]["name"], tried.as_str(), "{c}");
    assert_eq!(c["tries"], json!([tried]), "{c}");
    assert!(
        c.get("session").is_none() && c.get("budget").is_none(),
        "{c}"
    );
}

#[test]
fn context_reach() {
    let Some(host) = AgentHost::start("context_reach") else {
        return;
    };
    let (dir, project) = host.project();
    // Another project, made by a person.
    ok(host.fin(
        &host.server.root,
        &["project", "create", "other", "--name", "Other"],
    ));
    let other = host.server.root.join("other");
    let parent = host.open(&project, "draft");
    let ws = host.workspace(&dir, &parent);
    let elsewhere = other.display().to_string();
    assert_error(
        &host.agent(&parent, &ws, &["context", "--project", &elsewhere]),
        3,
        "PROJECT_NOT_FOUND",
    );
    // The parent's card, then a child of its own: the child sees itself, not that card.
    host.request(json!({ "op": "ask", "sessionId": parent.id, "command": "checkpoint" }));
    assert_error(
        &host.agent(&parent, &ws, &["checkpoint", "c1"]),
        8,
        "APPROVAL_PENDING",
    );
    let kid = host.open_child(&project, &parent, "fixer");
    let kws = host.workspace(&dir, &kid);
    let c = ok(host.agent(&kid, &kws, &["context"]));
    assert_eq!(c["session"]["id"], kid.id.as_str(), "{c}");
    assert_eq!(c["session"]["parent"], parent.id.as_str(), "{c}");
    assert_eq!(c["approvals"], json!({ "open": 0, "newest": [] }), "{c}");
    assert_eq!(c["children"], json!({ "count": 0, "newest": [] }), "{c}");
    let p = ok(host.agent(&parent, &ws, &["context"]));
    assert_eq!(p["approvals"]["open"], 1, "{p}");
}

#[test]
fn context_under_800_tokens() {
    let Some(host) = AgentHost::start("context_under_800_tokens") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open(&project, "draft");
    let ws = host.workspace(&dir, &s);
    // Decision 15's fixture: 300 cards, 64 children, 1,000 notes and 200 tries (so the answer
    // needs a cut).
    let seeded = host.request(json!({
        "op": "seed", "sessionId": s.id, "approvals": 300, "children": 64, "tries": 200, "notes": 1000,
    }));
    let set = |k: &str| strings(&seeded[k]).into_iter().collect::<BTreeSet<_>>();
    let (cards, kids, tries) = (set("approvals"), set("children"), set("tries"));

    let run = host.agent(&s, &ws, &["context"]);
    // As printed, newline included, rounded up.
    let tokens = run.stdout.len().div_ceil(4);
    assert!(tokens <= 800, "{tokens} tokens: {}", run.stdout);
    let c = ok(run);
    // Counts are totals, whatever the lists show.
    assert_eq!(c["approvals"]["open"], 300, "{c}");
    assert_eq!(c["children"]["count"], 64, "{c}");
    assert_eq!(c["notes"]["count"], 1000, "{c}");
    // Every note shown is a seeded one, cut to 200 characters by the server and whole.
    let seeded_notes = strings(&seeded["notes"]);
    for n in c["notes"]["newest"].as_array().unwrap() {
        let text = n["text"].as_str().unwrap();
        assert_eq!(text.chars().count(), 200, "{n}");
        assert!(
            seeded_notes.iter().any(|p| text.starts_with(p.as_str())),
            "{n}"
        );
    }
    // Every entry shown is a seeded one, whole: nothing is cut inside a field.
    for a in c["approvals"]["newest"].as_array().unwrap() {
        assert!(cards.contains(a["id"].as_str().unwrap()), "{a}");
        assert!(
            a["command"].as_str().unwrap().starts_with("seed.cmd-"),
            "{a}"
        );
    }
    for k in c["children"]["newest"].as_array().unwrap() {
        assert!(kids.contains(k["id"].as_str().unwrap()), "{k}");
    }
    let shown = strings(&c["tries"]);
    for t in &shown {
        assert!(tries.contains(t), "{t}");
    }
    // What was left out is counted.
    assert!(c["truncated"].is_object(), "the fixture needs a cut: {c}");
    assert_eq!(
        c["truncated"]["tries"].as_u64().unwrap_or(0) as usize,
        200 - shown.len(),
        "{c}"
    );
    eprintln!("context: {tokens} tokens, {}", c["truncated"]);
    assert_eq!(keys(&c["budget"]), kinds(), "{c}");
}

#[test]
fn budget_prints_every_kind() {
    let Some(host) = AgentHost::start("budget_prints_every_kind") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let run = host.agent(&s, &ws, &["budget"]);
    assert!(
        !run.stdout.to_lowercase().contains("render"),
        "{}",
        run.stdout
    );
    let b = ok(run);
    assert_eq!(keys(&b["budget"]), kinds(), "{b}");
    for k in KINDS {
        let line = &b["budget"][k];
        assert_eq!(
            keys(line),
            ["left", "limit", "reserved", "used"],
            "{k}: {b}"
        );
        let n = |f: &str| line[f].as_u64().unwrap();
        assert_eq!(
            n("left"),
            n("limit") - n("used") - n("reserved"),
            "{k}: {b}"
        );
    }
    // The defaults (`agent/budget.ts` `DEFAULT_BUDGET`): the run's caps beside the ledger's.
    assert_eq!(b["budget"]["tokens"]["limit"], 2_000_000);
    assert_eq!(b["budget"]["modelCalls"]["limit"], 60);
    assert_eq!(b["budget"]["toolCalls"]["limit"], 200);
}

#[test]
fn budget_only_answer_is_budget() {
    let Some(host) = AgentHost::start("budget_only_answer_is_budget") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let b = ok(host.agent(&s, &ws, &["budget"]));
    assert_eq!(keys(&b), ["budget"], "{b}");
    // `fin context` carries the same lines (one server view).
    let c = ok(host.agent(&s, &ws, &["context"]));
    for k in ["tokens", "moneyMicros", "modelCalls", "toolCalls"] {
        assert_eq!(c["budget"][k]["limit"], b["budget"][k]["limit"], "{k}");
    }
    // A person has no budget of its own.
    assert_eq!(ok(host.fin(&dir, &["budget"])), json!({}));
}

#[test]
fn context_flags_follow_batch_q() {
    let Some(host) = AgentHost::start("context_flags_follow_batch_q") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open(&project, "draft");
    let ws = host.workspace(&dir, &s);
    for cmd in ["context", "budget"] {
        let keyed = host.agent(&s, &ws, &[cmd, "--idem-key", "k1"]);
        assert_error(&keyed, 2, "USAGE");
        assert_eq!(keyed.json["error"]["details"]["flag"], "idem-key", "{cmd}");
    }
    // A session's branch is the server's: `--branch` is refused, not ignored.
    let root = s.root.clone().unwrap();
    let branched = host.agent(&s, &ws, &["context", "--branch", &root]);
    assert_error(&branched, 2, "USAGE");
    assert_eq!(branched.json["error"]["details"]["flag"], "branch");
    let before = ok(host.agent(&s, &ws, &["context"]));
    let dry = ok(host.agent(&s, &ws, &["context", "--dry-run"]));
    assert_eq!(dry["branch"], before["branch"], "{dry}");
    ok(host.agent(&s, &ws, &["budget", "--dry-run"]));
    let after = ok(host.agent(&s, &ws, &["context"]));
    assert_eq!(
        after["branch"], before["branch"],
        "nothing changed: {after}"
    );
    assert!(host.txs(&s).is_empty(), "no transaction");
}

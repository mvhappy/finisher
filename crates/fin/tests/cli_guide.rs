//! `fin guide [<topic>]` (plan 7G Task 8, Decision 16): the server's bundled skill topics, as a
//! person (every topic) and as a session (its role's). And the topics themselves: each `fin …`
//! they show, in a fenced block or in backticks, is a real invocation, parsed against
//! `fin schema commands` (as finisherd's fix strings are, readiness audit CLI-5).

use crate::support;

use std::collections::BTreeSet;

use serde_json::Value;
use support::agent_host::AgentHost;
use support::{assert_error, fin, ok, real_tempdir, repo_root};

const SKILLS: &str = "resources/plugins/bundled/agents/skills";

/// Every topic file: its name and text.
fn topics() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(repo_root().join(SKILLS))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&p).unwrap())
        })
        .collect();
    out.sort();
    out
}

/// Each `fin …` of a Markdown text: lines of fenced blocks that start with `fin `, and inline
/// code spans that do.
fn invocations(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            let l = line.trim();
            if l.starts_with("fin ") {
                out.push(l.to_string());
            }
            continue;
        }
        for (i, span) in line.split('`').enumerate() {
            if i % 2 == 1 && span.starts_with("fin ") {
                out.push(span.to_string());
            }
        }
    }
    out
}

/// Shell words: spaces split, double quotes group.
fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for ch in s.chars() {
        match ch {
            '"' => (quoted, any) = (!quoted, true),
            ' ' if !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    assert!(!quoted, "unclosed quote in {s}");
    if any {
        out.push(cur);
    }
    out
}

/// A flag's value count in a `fin schema commands` flag list: `Some(n)`, `None` for an open count.
fn flag_values(flags: &[Value], long: &str) -> Option<Option<u64>> {
    flags
        .iter()
        .find(|f| f["long"] == long)
        .map(|f| f["values"].as_u64())
}

/// Checks one invocation against the index; `Err` says why it is not one.
fn check(index: &Value, line: &str) -> Result<(), String> {
    let commands = index["commands"].as_array().unwrap();
    let globals = index["globals"].as_array().unwrap();
    let w = words(line);
    let rest = &w[1..];
    // The command: the longest run of words that names one (`fin item split`, `fin view`).
    let mut found: Option<(&Value, usize)> = None;
    for n in 1..=rest.len() {
        if rest[..n].iter().any(|x| x.starts_with('-')) {
            break;
        }
        let name = rest[..n].join(".");
        if let Some(c) = commands.iter().find(|c| c["name"] == name.as_str()) {
            found = Some((c, n));
        }
    }
    let (cmd, n) = found.ok_or_else(|| format!("names no command: {line}"))?;
    let flags = cmd["flags"].as_array().unwrap();
    let takes = cmd["positionals"].as_array().unwrap().len();
    let mut positionals = 0;
    let mut i = n;
    while i < rest.len() {
        let t = &rest[i];
        i += 1;
        if let Some(flag) = t.strip_prefix("--").map(|_| t.split('=').next().unwrap()) {
            let values = flag_values(flags, flag)
                .or_else(|| flag_values(globals, flag))
                .ok_or_else(|| format!("{} has no flag {flag}: {line}", cmd["name"]))?;
            if t.contains('=') {
                continue;
            }
            match values {
                Some(k) => {
                    let k = k as usize;
                    if i + k > rest.len() {
                        return Err(format!("{flag} needs {k} value(s): {line}"));
                    }
                    i += k;
                }
                None => {
                    while i < rest.len() && !rest[i].starts_with("--") {
                        i += 1;
                    }
                }
            }
        } else {
            positionals += 1;
        }
    }
    if positionals > 0 && takes == 0 {
        return Err(format!("{} takes no positional: {line}", cmd["name"]));
    }
    Ok(())
}

fn index() -> Value {
    let (_guard, dir) = real_tempdir();
    ok(fin(&dir, &dir, &["schema", "commands"]))
}

#[test]
fn every_fin_invocation_in_topics_parses() {
    let index = index();
    let (_guard, dir) = real_tempdir();
    let mut bad = Vec::new();
    let mut checked = 0;
    let mut named = BTreeSet::new();
    for (file, text) in topics() {
        for line in invocations(&text) {
            checked += 1;
            let w = words(&line);
            named.insert(w[1].clone());
            // `fin schema …` parses its own words (`schema param --scope`), which the index
            // cannot show: it is a read needing no project, so it is run.
            if w[1] == "schema" {
                let args: Vec<&str> = w[1..].iter().map(String::as_str).collect();
                let run = fin(&dir, &dir, &args);
                if run.code != 0 {
                    bad.push(format!("{file}: exit {}: {line}: {}", run.code, run.stdout));
                }
            } else if let Err(e) = check(&index, &line) {
                bad.push(format!("{file}: {e}"));
            }
        }
    }
    assert_eq!(bad, Vec::<String>::new());
    assert!(checked > 200, "{checked} invocations");
    assert!(named.len() > 20, "{named:?}");
}

#[test]
fn the_check_catches_what_is_not_an_invocation() {
    let index = index();
    for bad in [
        "fin job wait j1",
        "fin clip trim c4 --length 2s",
        "fin view c4",
        "fin listen --from",
        "fin nothing",
    ] {
        assert!(check(&index, bad).is_err(), "{bad}");
    }
    for good in [
        "fin wait j1",
        "fin clip trim c4 --end -0.5s --mode roll",
        "fin view --branch b1 --range 0s..2s --budget 600",
        "fin guide timeline-basics",
        "fin effect add c4 eq --set band1Type=highPass",
    ] {
        assert_eq!(check(&index, good), Ok(()), "{good}");
    }
    let spans = invocations("a `fin view` b `fin`\n```\nfin undo\n  fin redo\nnot fin\n```\n");
    assert_eq!(spans, ["fin view", "fin undo", "fin redo"]);
}

#[test]
fn guide_offline_is_server_unavailable() {
    // Server data where no server runs.
    let (_guard, dir) = real_tempdir();
    let run = fin(&dir.join("no-server"), &dir, &["guide", "--project", "."]);
    assert_error(&run, 5, "SERVER_UNAVAILABLE");
}

#[test]
fn guide_lists_and_serves_topics() {
    let Some(host) = AgentHost::start("guide_lists_and_serves_topics") else {
        return;
    };
    let (dir, project) = host.project();
    // A person: every topic, in name order, each by its qualified id (the topics are the bundled
    // `@finisher/agents` pack's skills, P0 Task 10).
    let all = ok(host.fin(&dir, &["guide"]));
    let slugs: Vec<&str> = all["topics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["slug"].as_str().unwrap())
        .collect();
    let files: Vec<String> = topics()
        .into_iter()
        .map(|(f, _)| format!("@finisher/agents:{}", f.trim_end_matches(".md")))
        .collect();
    assert_eq!(slugs, files);
    assert!(all["serverVersion"].is_string(), "{all}");
    // A session: its role's (the editor's: `timeline-basics` first).
    let s = host.open(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let own = ok(host.agent(&s, &ws, &["guide"]));
    let first = &own["topics"][0];
    assert_eq!(first["slug"], "@finisher/agents:timeline-basics", "{own}");
    assert!(first["summary"].as_str().is_some_and(|x| !x.is_empty()));
    assert!(own["topics"].as_array().unwrap().len() < files.len());
    // One topic's text, by its bare slug (a bundled pack's topic answers to it).
    let one = ok(host.agent(&s, &ws, &["guide", "trim-and-ripple"]));
    assert_eq!(one["topic"]["slug"], "@finisher/agents:trim-and-ripple");
    assert_eq!(one["topic"]["revision"], 1);
    assert!(
        one["topic"]["text"]
            .as_str()
            .unwrap()
            .contains("## Worked example")
    );
    // An unknown one: exit 3, the caller's list in the details.
    let run = host.agent(&s, &ws, &["guide", "no-such-topic"]);
    assert_error(&run, 3, "GUIDE_TOPIC_UNKNOWN");
    assert_eq!(run.json["error"]["details"]["topic"], "no-such-topic");
    assert_eq!(
        run.json["error"]["details"]["topics"][0], "@finisher/agents:timeline-basics",
        "{}",
        run.stdout
    );
    // A read: no `--idem-key`.
    assert_error(&host.fin(&dir, &["guide", "--idem-key", "k1"]), 2, "USAGE");
}

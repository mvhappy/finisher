//! `fin plugin plan`'s lines (8J Task 14) from a plan as the server answers it: what a role's
//! tools, models, budget and spawn say, the critic in words, an update's diff, the two hook
//! warnings, and that no control or bidirectional character reaches the terminal.

use serde_json::{Value, json};

use super::plan_lines;

fn plan(action: &str) -> Value {
    json!({
        "planId": "p0", "digest": "d", "action": action,
        "plugin": { "id": "@acme/agents", "version": "1.1.0" },
        "risk": "low", "permissions": [], "warnings": [],
        "agentFacing": true,
        "agentContent": {
            "roles": [{
                "id": "@acme/agents:editor", "title": "Editor", "critic": false,
                "tools": ["fin", "Read"], "models": { "builtin": "a/b" },
                "budget": { "tokens": 1000 },
                "spawn": { "roles": ["helper"], "maxChildren": 2 },
                "modeCeiling": "auto",
            }],
            "prompts": [{
                "id": "@acme/agents:make-shorts", "role": "editor", "mode": "draft",
                "budget": { "tokens": 500 },
            }],
            "skills": [{ "id": "@acme/agents:timeline-basics", "title": "Timeline basics" }],
        },
    })
}

fn has(lines: &[String], want: &str) -> bool {
    lines.iter().any(|l| l.contains(want))
}

#[test]
fn a_role_prints_tools_models_budget_spawn_and_ceiling() {
    let lines = plan_lines(&plan("install"));
    for want in [
        "Role @acme/agents:editor — Editor",
        "    tools: fin, Read",
        "    models: builtin a/b",
        "    budget: tokens 1000",
        "    may start roles: helper (at most 2 at once)",
        "    mode: up to auto",
        "Prompt @acme/agents:make-shorts — starts role editor in draft mode, budget tokens 500",
        "Skill @acme/agents:timeline-basics — Timeline basics",
    ] {
        assert!(has(&lines, want), "{want:?} in {lines:#?}");
    }
    // A first install has no diff and says nothing of one.
    assert!(!has(&lines, "agent-facing files"));
}

#[test]
fn the_critic_is_said_in_words() {
    let mut p = plan("install");
    assert!(has(&plan_lines(&p), "critic: no"));
    p["agentContent"]["roles"][0]["critic"] = json!(true);
    let lines = plan_lines(&p);
    assert!(
        has(&lines, "critic: yes — it declares itself the critic"),
        "{lines:#?}"
    );
    assert!(!has(&lines, "critic: no"));
}

#[test]
fn an_update_prints_its_diff_and_never_installs_unasked() {
    let mut p = plan("update");
    p["from"] = json!("1.0.0");
    p["agentContent"]["diff"] =
        json!("--- roles/editor.json\n+++ roles/editor.json\n@@ -1,1 +1,1 @@\n-old\n+new\n");
    let lines = plan_lines(&p);
    assert!(
        has(&lines, "Update @acme/agents 1.0.0 → 1.1.0"),
        "{lines:#?}"
    );
    assert!(has(&lines, "Changes to agent-facing files since 1.0.0:"));
    assert!(lines.contains(&"  -old".to_string()), "{lines:#?}");
    assert!(lines.contains(&"  +new".to_string()));
    assert!(has(&lines, "never installed without your approval"));
    // No diff on an update: it says so.
    p["agentContent"].as_object_mut().unwrap().remove("diff");
    assert!(has(&plan_lines(&p), "No agent-facing file changed."));
}

#[test]
fn hook_warnings_print_each_handler_with_its_policy() {
    let mut p = plan("install");
    p["warnings"] = json!([
        { "code": "blockingHooks", "details": { "handlers": [
            { "event": "PreCommand", "handler": "lint", "onTimeout": "block" },
            { "event": "UserPrompt", "handler": "guard", "onTimeout": "allow" },
        ]}},
        { "code": "addsAgentContext", "details": { "events": ["SessionStart", "UserPrompt"] } },
    ]);
    let lines = plan_lines(&p);
    assert!(has(&lines, "Hooks that can refuse an action:"));
    assert!(has(
        &lines,
        "  PreCommand lint (onTimeout block): if it fails, the action is refused"
    ));
    assert!(has(
        &lines,
        "  UserPrompt guard (onTimeout allow): if it fails, the action goes on"
    ));
    assert!(has(
        &lines,
        "Adds text agents read: on SessionStart, UserPrompt"
    ));
}

#[test]
fn control_and_bidi_characters_never_pass_raw() {
    let mut p = plan("update");
    p["from"] = json!("1.0.0");
    p["agentContent"]["roles"][0]["title"] = json!("Ed\u{1b}[2Jitor\u{202e}");
    p["agentContent"]["diff"] = json!("-a\r+b\u{9b}\tc\u{2066}\n");
    let lines = plan_lines(&p);
    let all = lines.join("\n");
    assert!(all.contains("Ed\\u{1b}[2Jitor\\u{202e}"), "{all}");
    assert!(all.contains("-a\\u{d}+b\\u{9b}  c\\u{2066}"), "{all}");
    assert!(
        !all.chars().any(|c| (c.is_control() && c != '\n')
            || ('\u{202a}'..='\u{202e}').contains(&c)
            || ('\u{2066}'..='\u{2069}').contains(&c)),
        "{all:?}"
    );
}

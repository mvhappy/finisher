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

#[test]
fn format_and_tag_characters_print_escaped() {
    // Zero-width and tag characters (`Cf`) hide text from a person and spell it for a model:
    // each is shown as `\u{…}`, not passed on.
    let mut p = plan("update");
    p["from"] = json!("1.0.0");
    p["agentContent"]["diff"] = json!("+say\u{200b}hi\u{e0041}\u{feff}\u{2060}\u{2028}\n");
    p["agentContent"]["roles"][0]["tools"] = json!(["fin\u{e0041}"]);
    let all = plan_lines(&p).join("\n");
    assert!(
        all.contains("+say\\u{200b}hi\\u{e0041}\\u{feff}\\u{2060}\\u{2028}"),
        "{all}"
    );
    assert!(all.contains("tools: fin\\u{e0041}"), "{all}");
    for c in ['\u{200b}', '\u{e0041}', '\u{feff}', '\u{2060}', '\u{2028}'] {
        assert!(!all.contains(c), "{c:?} in {all:?}");
    }
}

#[test]
fn a_line_ending_change_is_shown() {
    // LF → CRLF changes a line without changing its words: the `\r` is shown on both lines.
    let mut p = plan("update");
    p["from"] = json!("1.0.0");
    p["agentContent"]["diff"] = json!("--- a.md\n+++ a.md\n@@ -1,1 +1,1 @@\n-same\n+same\r\n");
    let lines = plan_lines(&p);
    assert!(lines.contains(&"  -same".to_string()), "{lines:#?}");
    assert!(lines.contains(&"  +same\\u{d}".to_string()), "{lines:#?}");
}

#[test]
fn money_is_printed_as_money() {
    let mut p = plan("install");
    p["agentContent"]["roles"][0]["budget"] = json!({ "tokens": 1000, "moneyMicros": 5_000_000 });
    p["agentContent"]["prompts"][0]["budget"] = json!({ "moneyMicros": 1500 });
    let lines = plan_lines(&p);
    assert!(
        has(&lines, "    budget: money $5.00, tokens 1000"),
        "{lines:#?}"
    );
    assert!(has(&lines, "budget money $0.0015"), "{lines:#?}");
}

#[test]
fn a_diff_too_large_to_carry_says_so() {
    let mut p = plan("update");
    p["from"] = json!("1.0.0");
    p["agentContent"]["diff"] =
        json!("The text diff is 9 bytes.\nroles/a.json: 1 bytes -> 2 bytes\n");
    p["agentContent"]["diffTooLarge"] = json!(true);
    let lines = plan_lines(&p);
    assert!(has(&lines, "(too large to show"), "{lines:#?}");
    assert!(
        has(&lines, "roles/a.json: 1 bytes -> 2 bytes"),
        "{lines:#?}"
    );
}

#[test]
fn a_withheld_diff_says_how_big_it_was() {
    // `finisherd` leaves the diff out for a caller who is not a person present and says so.
    let mut p = plan("update");
    p["from"] = json!("1.0.0");
    p["agentContent"]["diffWithheld"] = json!({ "reason": "notPresent", "bytes": 1234 });
    let lines = plan_lines(&p);
    assert!(
        has(
            &lines,
            "Changes to agent-facing files are not shown to this caller (1234 bytes): a person present sees them."
        ),
        "{lines:#?}"
    );
    assert!(!has(&lines, "No agent-facing file changed."), "{lines:#?}");
}

#[test]
fn a_tab_prints_as_two_spaces_everywhere_and_the_screens_agree() {
    // The console's `shown` does the same (`console-plan-agent-content.test.ts`).
    let mut p = plan("update");
    p["from"] = json!("1.0.0");
    p["agentContent"]["roles"][0]["title"] = json!("Ed\titor");
    p["agentContent"]["diff"] = json!("+a\tb\n");
    let lines = plan_lines(&p);
    assert!(
        has(&lines, "Role @acme/agents:editor — Ed  itor"),
        "{lines:#?}"
    );
    assert!(lines.contains(&"  +a  b".to_string()), "{lines:#?}");
}

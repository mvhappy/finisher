//! `plugin enable <id> --project <p>` (plan 8J Task 1, Decision 3) against a real `finisherd`:
//! it ends one project's crash loop alone. `fin` sends the project's id as `projectId` and is
//! refused like any human-only call (a `local` principal); the console's call with `projectId`
//! is a person's. The bundled `@finisher/captions-basic` pack is installed at every start, so no
//! registry is needed; it is a content pack, so it never crash-loops: a real loop needs a code
//! plugin from a registry, which `scripts/e2e/plugin-code.mjs` (step 7) builds, loops and ends.
//! Here the console is refused for what is true: no loop in the project, an id no project has,
//! an id that is not a project's.

use crate::support;

use serde_json::{Value, json};
use support::console::{Console, error_code};
use support::{Server, assert_error, fin, ok};

const PACK: &str = "@finisher/captions-basic";

#[test]
fn fin_plugin_enable_project_is_human_only_and_the_console_ends_one_project() {
    let Some(server) = Server::start("fin_plugin_enable_project") else {
        return;
    };
    let created: Value = ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let id = created["project"]["projectId"]
        .as_str()
        .or_else(|| created["projectId"].as_str())
        .unwrap_or_else(|| panic!("no project id: {created}"))
        .to_owned();
    let dir = server.root.join("film");
    let dir_arg = dir.display().to_string();

    // `fin` is not a person: refused human-only, for the folder or the id alike.
    for p in [dir_arg.as_str(), id.as_str()] {
        let r = fin(
            &server.sd,
            &server.root,
            &["plugin", "enable", PACK, "--project", p],
        );
        assert_error(&r, 7, "HUMAN_ONLY");
        assert_eq!(
            r.json["error"]["details"]["principal"], "local",
            "{}",
            r.stdout
        );
    }

    // The console is a person, and is told what is true: the pack has no loop in the project,
    // no project has the id, and `typo` is no project's id (the payload's schema refuses it).
    let mut console = Console::open(&server);
    let none = console.confirmed("plugin.enable", json!({ "id": PACK, "projectId": id }));
    let e = &none["cause"][0]["error"];
    assert_eq!(e["code"], "INVALID_REQUEST", "{none}");
    assert_eq!(e["details"]["reason"], "noCrashLoop", "{none}");
    let unknown = console.confirmed(
        "plugin.enable",
        json!({ "id": PACK, "projectId": "01unknown0000000000000000a" }),
    );
    assert_eq!(
        unknown["cause"][0]["error"]["details"]["reason"], "unknownProject",
        "{unknown}"
    );
    let typo = console.confirmed("plugin.enable", json!({ "id": PACK, "projectId": "typo" }));
    assert_eq!(
        error_code(&typo).as_deref(),
        Some("INVALID_REQUEST"),
        "{typo}"
    );
    // Nothing changed: the pack is still enabled on the server.
    let list = console.call("plugin.list", json!({}));
    let row = list["value"]["plugins"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["id"] == PACK))
        .unwrap_or_else(|| panic!("{list}"));
    assert_eq!(row["state"], "active", "{list}");
    assert!(row.get("problems").is_none(), "{list}");
}

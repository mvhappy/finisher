//! `plugin enable <id> --project <p>` (plan 8J Task 1, Decision 3) against a real `finisherd`:
//! it ends one project's crash loop alone. `fin` sends the project's id as `projectId` and is
//! refused like any human-only call (a `local` principal); the console's call with `projectId`
//! is a person's, and succeeds. The bundled `@finisher/captions-basic` pack is installed at
//! every start, so no registry is needed.

mod support;

use serde_json::{Value, json};
use support::console::Console;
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

    // The console is: the project's loop (none here) ends, nothing else changes.
    let mut console = Console::open(&server);
    let done = console.confirmed_ok("plugin.enable", json!({ "id": PACK, "projectId": id }));
    assert_eq!(done["installed"]["id"], PACK, "{done}");
    assert_eq!(done["installed"]["state"], "active", "{done}");
}

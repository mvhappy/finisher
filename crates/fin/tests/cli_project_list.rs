//! `fin project list` and `fin project open --id` (#341, arch D50) against a real `finisherd`:
//! the projects the server knows, newest first, from any folder; a listed project opened by its
//! id. The tests print `SKIPPED <test>: <reason>` and pass when Node or fin-node is missing,
//! unless `FIN_REQUIRE_SERVER=1`.

use crate::support;

use serde_json::{Value, json};
use support::{Server, assert_error, fin, ok};

/// Two projects made in order: the list names both, the newest first, each open and available
/// with its name and folder; it is read outside any project folder (server-level).
#[test]
fn project_list_names_the_servers_projects() {
    let Some(server) = Server::start("project_list_names_the_servers_projects") else {
        return;
    };
    let (sd, root) = (&server.sd, &server.root);
    let mut ids = Vec::new();
    for (dir, name) in [("one", "One"), ("two", "Two")] {
        let made = ok(fin(sd, root, &["project", "create", dir, "--name", name]));
        // Opened, so the index records when.
        let opened = ok(fin(sd, root, &["project", "open", dir]));
        assert_eq!(opened["project"]["projectId"], made["project"]["projectId"]);
        ids.push(made["project"]["projectId"].clone());
    }
    let listed = ok(fin(sd, root, &["project", "list"]));
    let projects = listed["projects"].as_array().unwrap();
    let find = |id: &Value| {
        (projects.iter())
            .position(|p| p["projectId"] == *id)
            .unwrap_or_else(|| panic!("{id} not listed: {listed}"))
    };
    let (one, two) = (find(&ids[0]), find(&ids[1]));
    assert!(two < one, "newest first: {listed}");
    let p = &projects[one];
    assert_eq!(p["name"], "One", "{listed}");
    assert_eq!((&p["open"], &p["available"]), (&json!(true), &json!(true)));
    assert_eq!(p["dir"], root.join("one").display().to_string(), "{listed}");
    assert!(p["lastOpenedAt"].is_number(), "{listed}");
}

/// A listed project opens by its id, as by its folder; exactly one of the folder and `--id`.
#[test]
fn project_open_by_id() {
    let Some(server) = Server::start("project_open_by_id") else {
        return;
    };
    let (sd, root) = (&server.sd, &server.root);
    let made = ok(fin(
        sd,
        root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let id = made["project"]["projectId"].as_str().unwrap().to_string();
    let opened = ok(fin(sd, root, &["project", "open", "--id", &id]));
    assert_eq!(opened["project"]["projectId"], id, "{opened}");
    assert_eq!(opened["resolved"], json!({ "projectId": id }), "{opened}");
    let unknown = fin(sd, root, &["project", "open", "--id", "p_nope"]);
    assert_error(&unknown, 3, "PROJECT_NOT_FOUND");
    for args in [
        &["project", "open", "film", "--id", id.as_str()][..],
        &["project", "open"][..],
        &["project", "open", "--id", id.as_str(), "--relocate"][..],
    ] {
        assert_error(&fin(sd, root, args), 2, "USAGE");
    }
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}

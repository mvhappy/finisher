//! `plugin_out`'s unit tests: what the output check refuses that the TS types refuse too
//! (#571).

use serde_json::{Value, json};

use crate::registry::find;
use crate::registry_output::{Output, schema_of_output};

/// The output check of the command `id`.
fn check(id: &str, doc: &Value) -> Result<(), String> {
    match find(id).unwrap_or_else(|| panic!("{id}")).output {
        Output::Document(s) => (s.check)(doc),
        _ => panic!("{id} is not a typed document"),
    }
}

fn entry() -> Value {
    json!({
        "id": "local", "kind": "local", "rootSha256": "ab", "freshness": "relaxed",
        "trusted": { "rootVersion": 1 }, "pluginsTotal": 0, "advisoriesTotal": 0, "maxStaleDays": 30,
        "addedBy": "person", "addedAt": 0,
    })
}

fn report() -> Value {
    json!({
        "rootVersion": 1, "timestampVersion": 1, "snapshotVersion": 1, "targetsVersion": 1,
        "rootsAdded": 0, "changed": false, "warnings": [],
    })
}

fn refresh(result: Value) -> Value {
    json!({ "byHuman": true, "results": [result], "applied": { "revocations": [], "updates": [] } })
}

#[test]
fn a_refresh_result_is_tagged_by_kind() {
    // #571 item 31: a literal tag, not a boolean `ok`.
    let error = json!({ "code": "REGISTRY_UNREACHABLE", "message": "m" });
    let done =
        json!({ "id": "local", "kind": "refreshed", "registryView": entry(), "report": report() });
    let failed = json!({ "id": "local", "kind": "failed", "error": error });
    assert_eq!(check("registry.refresh", &refresh(done.clone())), Ok(()));
    assert_eq!(check("registry.refresh", &refresh(failed.clone())), Ok(()));
    // `{kind: failed, registry, report}` is neither branch, nor `{kind: refreshed, error}`.
    let mut wrong = done;
    wrong["kind"] = json!("failed");
    assert!(check("registry.refresh", &refresh(wrong)).is_err());
    let mut wrong = failed;
    wrong["kind"] = json!("refreshed");
    assert!(check("registry.refresh", &refresh(wrong)).is_err());
}

fn commands(args: Value) -> Value {
    json!({
        "digest": "d", "source": "server",
        "commands": [{
            "name": "plugin:@acme/x/go", "plugin": "@acme/x", "version": "1.0.0", "command": "go",
            "synopsis": "fin @acme/x go", "title": "go.title", "writes": false, "timeoutS": 30,
            "args": args,
        }],
    })
}

#[test]
fn a_plugin_commands_args_is_an_object() {
    let schema = json!({ "type": "object", "additionalProperties": false, "properties": {} });
    assert_eq!(check("plugin.commands", &commands(schema)), Ok(()));
    for not_an_object in [json!(null), json!(true), json!(3), json!("s"), json!([])] {
        let doc = commands(not_an_object.clone());
        assert!(check("plugin.commands", &doc).is_err(), "{not_an_object}");
    }
}

fn ls(days: Value) -> Value {
    json!({
        "plugins": [],
        "warnings": [{
            "code": "REGISTRY_STALE", "message": "m",
            "details": { "plugin": "@acme/x", "registry": "local", "days": days }, "fix": "f",
        }],
    })
}

#[test]
fn a_stale_warnings_days_fits_its_source() {
    // A registry's `staleDays` is a u16 (fin-registry's `RegistryStatus`), and `plugin.list`'s
    // `registryStaleDays` is that value.
    assert_eq!(check("plugin.ls", &ls(json!(u16::MAX))), Ok(()));
    assert!(check("plugin.ls", &ls(json!(u32::from(u16::MAX) + 1))).is_err());
    let schema = schema_of_output(find("plugin.ls").unwrap());
    let defs = &schema["$defs"];
    assert_eq!(
        defs["StaleDetails"]["properties"]["days"]["maximum"], 65535,
        "{schema}"
    );
    let row = &defs["InstalledRow"]["properties"]["registryStaleDays"];
    assert!(row.to_string().contains("65535"), "{row}");
}

fn installed(problems: Value) -> Value {
    json!({
        "id": "@acme/x", "version": "1.0.0", "source": "registry", "registryId": "local",
        "kind": "code", "enabled": true, "state": "active", "autoUpdate": false,
        "installedBy": "console:console", "installedAt": 0, "problems": problems,
    })
}

#[test]
fn an_installed_rows_crash_loops_are_shown_in_ls_and_info() {
    // 8J Task 1: a project's or a library's loop, with when it began.
    let loops = json!([
        { "code": "PLUGIN_CRASH_LOOP", "projectId": "01projecta0000000000000000", "startedAt": 1_795_900_000_000_u64 },
        { "code": "PLUGIN_CRASH_LOOP", "libraryId": "01library10000000000000000", "startedAt": 1_795_900_000_001_u64 },
    ]);
    let ls = json!({ "plugins": [installed(loops.clone())] });
    assert_eq!(check("plugin.ls", &ls), Ok(()));
    let info = json!({ "id": "@acme/x", "installed": installed(loops), "registries": [] });
    assert_eq!(check("plugin.info", &info), Ok(()));
    // Another code, or a loop without `startedAt`, is not one.
    let other = json!([{ "code": "PLUGIN_DISABLED", "projectId": "p", "startedAt": 1_795_900_000_000_u64 }]);
    assert!(check("plugin.ls", &json!({ "plugins": [installed(other)] })).is_err());
    let no_since = json!([{ "code": "PLUGIN_CRASH_LOOP", "projectId": "p" }]);
    assert!(check("plugin.ls", &json!({ "plugins": [installed(no_since)] })).is_err());
}

#[test]
fn an_update_that_asks_for_more_is_shown_pending() {
    // Owner decision 2026-11-30 (#877): the refresh's `applied.pending`, the row's
    // `pendingUpdate` and a bundled plugin's `asksMore` carry the permission diff.
    let net = json!({ "perm": "net", "origins": ["https://a.example.org"] });
    let wider =
        json!({ "perm": "net", "origins": ["https://a.example.org", "https://b.example.org"] });
    let diff =
        json!({ "added": [], "widened": [{ "granted": net, "asked": wider }], "riskUp": false });
    let mut update =
        json!({ "version": "1.1.0", "registryId": "local", "foundAt": 1_795_900_000_000_u64 });
    update
        .as_object_mut()
        .unwrap()
        .extend(diff.as_object().unwrap().clone());
    let mut row = installed(json!(null));
    row["pendingUpdate"] = update.clone();
    assert_eq!(check("plugin.ls", &json!({ "plugins": [row] })), Ok(()));
    let mut found = update.clone();
    found["id"] = json!("@acme/x");
    found["from"] = json!("1.0.0");
    let mut r = refresh(
        json!({ "id": "local", "kind": "refreshed", "registryView": entry(), "report": report() }),
    );
    r["applied"]["pending"] = json!([found]);
    assert_eq!(check("registry.refresh", &r), Ok(()));
    let mut notice = diff.clone();
    notice["from"] = json!("1.0.0");
    let bundled = json!({ "integrity": "hashesOnly", "plugins": [{ "id": "@finisher/x", "version": "1.1.0", "ok": true, "asksMore": notice }] });
    assert_eq!(
        check("plugin.ls", &json!({ "plugins": [], "bundled": bundled })),
        Ok(())
    );
    // A permission fin-plugin-api would not parse is not one.
    let mut bad = installed(json!(null));
    bad["pendingUpdate"] = update;
    bad["pendingUpdate"]["added"] = json!([{ "perm": "net" }]);
    assert!(check("plugin.ls", &json!({ "plugins": [bad] })).is_err());
}

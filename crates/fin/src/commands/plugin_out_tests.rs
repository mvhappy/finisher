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
        "trusted": { "root": 1 }, "plugins": 0, "advisories": 0, "maxStaleDays": 30,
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
    json!({ "byHuman": true, "results": [result], "applied": { "revoked": [], "updated": [] } })
}

#[test]
fn a_refresh_result_carries_its_own_ok() {
    let error = json!({ "code": "REGISTRY_UNREACHABLE", "message": "m" });
    let ok = json!({ "id": "local", "ok": true, "status": entry(), "report": report() });
    let failed = json!({ "id": "local", "ok": false, "error": error });
    assert_eq!(check("registry.refresh", &refresh(ok.clone())), Ok(()));
    assert_eq!(check("registry.refresh", &refresh(failed.clone())), Ok(()));
    // `{ok: false, status, report}` is neither branch, nor `{ok: true, error}`.
    let mut ok_false = ok;
    ok_false["ok"] = json!(false);
    assert!(check("registry.refresh", &refresh(ok_false)).is_err());
    let mut failed_true = failed;
    failed_true["ok"] = json!(true);
    assert!(check("registry.refresh", &refresh(failed_true)).is_err());
}

#[test]
fn a_refresh_results_ok_is_a_const_in_its_schema() {
    let schema = schema_of_output(find("registry.refresh").unwrap());
    let defs = &schema["$defs"];
    assert_eq!(
        defs["RefreshOk"]["properties"]["ok"]["const"], true,
        "{schema}"
    );
    assert_eq!(
        defs["RefreshFailed"]["properties"]["ok"]["const"], false,
        "{schema}"
    );
}

fn commands(args: Value) -> Value {
    json!({
        "digest": "d", "source": "server",
        "commands": [{
            "name": "plugin:@acme/x/go", "plugin": "@acme/x", "version": "1.0.0", "command": "go",
            "usage": "fin @acme/x go", "title": "go.title", "writes": false, "timeoutS": 30,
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

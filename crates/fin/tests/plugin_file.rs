//! `fin plugin file ls` and `fin plugin file run` (plan 8L Task 7) against a real `finisherd`: a
//! registry built by the test-hooks fin-node publishes `@acme/tools`, a code plugin whose program
//! is the test probe (`apps/finisherd/test/fixtures/plugins/probe`) with an import and an export
//! file command; the console installs it (now through real manifest validation) and `fin` (a
//! `local` principal) runs them. A scripted server stands in for the refusals a real one cannot
//! be made to give on cue (`exit_codes_parity`).

mod support;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use support::console::Console;
use support::fontserver::{test_native_dir, why_no_test_hooks};
use support::scripted::{Reply, Scripted};
use support::{Run, Server, fin_env, ok};

const ID: &str = "@acme/tools";
const IMPORT: &str = "plugin:@acme/tools/import-srt";
const EXPORT: &str = "plugin:@acme/tools/export-edl";
const SRT: &str = "1\n00:00:00,000 --> 00:00:01,000\nhello\n";

/// The arguments of both commands: one integer flag, and `script` (what the test probe does, as JSON).
fn args_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "offsetMs": { "type": "integer", "minimum": 0 },
            "script": { "type": "string", "maxLength": 100000 },
        },
        "additionalProperties": false,
    })
}

fn package() -> Value {
    let probe = support::repo_root().join("apps/finisherd/test/fixtures/plugins/probe/main.mjs");
    let file_commands = json!([
        { "name": "import-srt", "title": "file.importSrt", "direction": "import",
          "accepts": ["application/x-subrip", "text/vtt"], "args": args_schema() },
        { "name": "export-edl", "title": "file.exportEdl", "direction": "export",
          "produces": ["text/x-edl"], "args": args_schema() },
    ]);
    json!({
        "id": ID, "version": "1.0.0", "kind": "code",
        "permissions": [{ "perm": "project:read" }, { "perm": "project:write" }],
        "manifest": {
            "hostApi": "^1.1",
            "requires": ["kind:fileCommands"],
            "runtime": { "type": "node", "main": "dist/plugin.mjs", "node": ">=24.22" },
            "messages": "messages", "locales": ["en"],
            "contributes": { "fileCommands": file_commands },
        },
        "files": {
            "dist/plugin.mjs": std::fs::read_to_string(probe).unwrap(),
            "dist/kinds.json": json!([{ "kind": "plugin.file", "version": 1 }]).to_string(),
            "messages/en.json": json!({ "file.importSrt": "Import SRT", "file.exportEdl": "Export EDL" }).to_string(),
        },
    })
}

struct Rig {
    server: Server,
    project: PathBuf,
    cache: PathBuf,
}

impl Rig {
    /// A test-hooks server with `@acme/tools` installed and enabled, and a project `film`.
    fn start(test: &str) -> Option<Rig> {
        let env: Vec<(String, OsString)> =
            vec![("FIN_NODE_BINARY_DIR".into(), test_native_dir().into())];
        let server = Server::start_with(test, env, why_no_test_hooks())?;
        let (dir, sha) =
            support::registry::build(&server.root, "team", &json!({ "packages": [package()] }));
        let mut console = Console::open(&server);
        console.confirmed_ok(
            "registry.add",
            json!({ "cfg": { "id": "team", "path": dir }, "root": { "kind": "sha256", "sha256": sha } }),
        );
        let refreshed = console.call("registry.refresh", json!({ "id": "team" }));
        assert_eq!(refreshed["_tag"], "Success", "{refreshed}");
        let plan = console.call("plugin.plan", json!({ "id": ID, "version": "1.0.0" }));
        assert_eq!(plan["_tag"], "Success", "{plan}");
        let plan = &plan["value"];
        console.confirmed_ok(
            "plugin.install",
            json!({ "planId": plan["planId"], "digest": plan["digest"], "accept": { "thirdPartyCode": true } }),
        );
        console.confirmed_ok("plugin.enable", json!({ "id": ID }));
        let cache = server.root.join("fin-cache");
        let rig = Rig {
            project: server.root.join("film"),
            server,
            cache,
        };
        ok(rig.fin_at(
            &rig.server.root,
            &["project", "create", "film", "--name", "Film"],
        ));
        std::fs::write(rig.project.join("subs.srt"), SRT).unwrap();
        Some(rig)
    }

    fn fin_at(&self, cwd: &Path, args: &[&str]) -> Run {
        let env: [(&str, &OsStr); 1] = [("FIN_CACHE_DIR", self.cache.as_os_str())];
        fin_env(&self.server.sd, cwd, args, &env)
    }

    fn fin(&self, args: &[&str]) -> Run {
        self.fin_at(&self.project, args)
    }
}

fn error_code(run: &Run) -> &str {
    run.json["error"]["code"].as_str().unwrap_or("")
}

#[test]
fn fin_plugin_file_import_export_round_trip() {
    let Some(rig) = Rig::start("fin_plugin_file_import_export_round_trip") else {
        return;
    };
    // The list: both commands with their direction and types, sorted, with a usage line.
    let list = ok(rig.fin(&["plugin", "file", "ls"]));
    let names: Vec<&str> = list["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, [EXPORT, IMPORT], "{list}");
    let import = &list["commands"][1];
    assert_eq!(import["direction"], "import");
    assert_eq!(
        import["accepts"],
        json!(["application/x-subrip", "text/vtt"])
    );
    assert!(
        import["synopsis"]
            .as_str()
            .unwrap()
            .contains("--from <path>"),
        "{import}"
    );
    assert_eq!(list["commands"][0]["produces"], json!(["text/x-edl"]));
    let one = ok(rig.fin(&["plugin", "file", "ls", ID]));
    assert_eq!(one["plugin"], ID);
    assert_eq!(one["commands"].as_array().unwrap().len(), 2);

    // An import: a dry run plans it, the real run commits it as the plugin's transaction.
    let tx = json!({ "script": json!({ "answer": { "direction": "import", "tx": { "ops": [
        { "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "from import" }
    ] } } }).to_string() })
    .to_string();
    let run_import = |extra: &[&str]| {
        let mut args = vec!["plugin", "file", "run", IMPORT, "--from", "subs.srt"];
        args.extend_from_slice(extra);
        args.extend(["--", "--args-json", &tx]);
        rig.fin(&args)
    };
    let dry = ok(run_import(&["--dry-run"]));
    assert_eq!(dry["direction"], "import", "{dry}");
    assert_eq!(
        (
            dry["result"]["outcome"].clone(),
            dry["result"]["dryRun"].clone()
        ),
        (json!("data"), json!(true)),
        "{dry}"
    );
    let rev = dry["result"]["rev"].as_u64().unwrap();
    assert!(!ok(rig.fin(&["view"])).to_string().contains("from import"));
    let done = ok(run_import(&[]));
    assert_eq!(done["result"]["outcome"], "accepted", "{done}");
    assert_eq!(done["result"]["rev"], rev + 1, "{done}");
    assert!(ok(rig.fin(&["view"])).to_string().contains("from import"));

    // An export writes into the shared exports folder and answers where.
    let export = json!({ "script": json!({
        "outputs": [{ "name": "cut.edl", "text": "TITLE" }],
        "answer": { "direction": "export", "files": [{ "name": "cut.edl", "mediaType": "text/x-edl", "bytes": 5 }] }
    }).to_string() })
    .to_string();
    let exported = ok(rig.fin(&[
        "plugin",
        "file",
        "run",
        EXPORT,
        "--",
        "--args-json",
        &export,
    ]));
    assert_eq!(exported["direction"], "export", "{exported}");
    assert_eq!(
        exported["files"][0]["placed"]["path"], "workspace/shared/exports/tools/cut.edl",
        "{exported}"
    );
    assert_eq!(
        std::fs::read_to_string(rig.project.join("workspace/shared/exports/tools/cut.edl"))
            .unwrap(),
        "TITLE"
    );

    // The command line is fin's to refuse (2) before any run; the server's refusals keep theirs.
    assert_eq!(
        rig.fin(&["plugin", "file", "run", IMPORT]).code,
        2,
        "an import needs --from"
    );
    assert_eq!(
        rig.fin(&["plugin", "file", "run", EXPORT, "--from", "subs.srt"])
            .code,
        2
    );
    assert_eq!(
        rig.fin(&["plugin", "file", "run", EXPORT, "--dry-run"])
            .code,
        2
    );
    let unknown = rig.fin(&["plugin", "file", "run", "plugin:@acme/tools/nope"]);
    assert_eq!(
        (unknown.code, error_code(&unknown)),
        (3, "PLUGIN_NOT_FOUND")
    );
    let bad = rig.fin(&[
        "plugin",
        "file",
        "run",
        IMPORT,
        "--from",
        "subs.srt",
        "--",
        "--offset-ms",
        "-5",
    ]);
    assert_eq!(
        (bad.code, error_code(&bad)),
        (3, "PLUGIN_COMMAND_ARGS"),
        "{}",
        bad.stdout
    );
    std::fs::write(rig.project.join("notes.txt"), "x").unwrap();
    let refused = rig.fin(&["plugin", "file", "run", IMPORT, "--from", "notes.txt"]);
    assert_eq!(
        (refused.code, error_code(&refused)),
        (3, "FILE_TYPE_REFUSED")
    );
}

#[test]
fn exit_codes_parity() {
    // Every code a file command's run answers exits as the error catalogue's class says, the
    // one table `fin` and the console read.
    let info = json!({
        "name": IMPORT, "plugin": "@acme/tools@1.0.0", "command": "import-srt", "title": "t",
        "direction": "import", "accepts": ["application/x-subrip"], "timeoutS": 600,
        "args": { "type": "object", "additionalProperties": false },
    });
    // Each code with the details its catalogue row declares.
    let codes: [(&str, Value); 12] = [
        ("PLUGIN_NOT_FOUND", json!({ "name": IMPORT })),
        (
            "PLUGIN_COMMAND_ARGS",
            json!({ "name": IMPORT, "problems": [] }),
        ),
        ("INVALID_REQUEST", json!({ "field": "from" })),
        ("FILE_TYPE_REFUSED", json!({ "accepts": ["text/vtt"] })),
        ("FILE_INPUT_TOO_LARGE", json!({ "max": 1 })),
        (
            "FILE_OUTPUT_INVALID",
            json!({ "file": "a.edl", "reason": "size" }),
        ),
        (
            "PATH_NOT_ALLOWED",
            json!({ "path": "a", "reason": "outsideRoots" }),
        ),
        ("CONFLICT", json!({})),
        ("PLUGIN_PERMISSION_DENIED", json!({})),
        ("PLUGIN_RUNTIME_UNAVAILABLE", json!({})),
        ("PLUGIN_TIMEOUT", json!({ "name": IMPORT, "timeoutS": 1 })),
        (
            "EXPORT_DESTINATION",
            json!({ "reason": "link", "file": { "external": true, "name": "a" } }),
        ),
    ];
    for (code, details) in codes {
        let info = info.clone();
        let fake = Scripted::start(move |tag, _| match tag {
            "plugin.file.list" => Reply::Ok(json!({ "digest": "d", "commands": [info.clone()] })),
            "plugin.file.run" => Reply::fail(code, details.clone()),
            other => support::scripted::basics(other)
                .unwrap_or_else(|| Reply::fail("INTERNAL", json!({}))),
        });
        let run = fake.run(&["plugin", "file", "run", IMPORT, "--from", "subs.srt"]);
        let want = fin_errors::find(code).unwrap().class.exit();
        assert_eq!((run.code, error_code(&run)), (want, code), "{}", run.stdout);
    }
}

//! Unit tests of `main.rs`: argument parsing and the registry's samples.

use super::*;

fn args(s: &str) -> Vec<OsString> {
    std::iter::once("fin")
        .chain(s.split_whitespace())
        .map(OsString::from)
        .collect()
}

/// One sample command line per registry command, in registry order
/// (`tests/fixtures/registry-samples.txt`, which `tests/cli_idem_guard.rs` runs too).
static SAMPLES: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| {
    include_str!("../tests/fixtures/registry-samples.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect()
});

#[test]
fn every_registry_command_parses() {
    let samples = &*SAMPLES;
    let commands: Vec<_> = registry::commands().collect();
    assert_eq!(samples.len(), commands.len());
    for (sample, command) in samples.iter().zip(commands) {
        assert!(
            sample.starts_with(&command.name.replace('.', " ")),
            "{sample} vs {}",
            command.name
        );
        // The name `FIN_CALL`'s default and the flag guard key on is the registry's (`schema
        // param`, a read, is `schema` with an argument).
        let (_, name, id) = parse_named(args(sample)).unwrap_or_else(|e| panic!("{sample}: {e:?}"));
        let want = command.name.strip_suffix(".param").unwrap_or(command.name);
        assert_eq!(name.as_deref(), Some(want), "{sample}");
        // The output check and the journal name each command by its own row (#571):
        // `schema param` is `schema.param`.
        assert_eq!(id.as_deref(), Some(command.name), "{sample}");
    }
}

/// Decision 7 from argv: the 4B command lines, parsed by this `fin` (new flags absent, no
/// `--timeline`), hash to the values the 4B fixture pinned.
#[test]
fn args_hash_of_4b_inputs_is_unchanged_from_argv() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fin-store/tests/fixtures/4b/expected.json");
    let expected: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let pinned = expected["argsHashes"].as_array().unwrap();
    let lines = [
        "clip insert --track t1 --at end --asset a1 --dur 2s",
        "clip trim c3 --start +0.5s",
        "clip delete c2",
    ];
    assert_eq!(pinned.len(), lines.len());
    for (line, case) in lines.iter().zip(pinned) {
        let step = match parse(args(line)).unwrap().command {
            Some(Cmd::Clip(ClipCmd::Insert(a))) => Write::ClipInsert(a),
            Some(Cmd::Clip(ClipCmd::Trim(a))) => Write::ClipTrim(a),
            Some(Cmd::Clip(ClipCmd::Delete(a))) => Write::ClipDelete(a),
            other => panic!("{line}: {other:?}"),
        };
        let input = commands::input(&step);
        assert_eq!(
            input,
            json!({ "cmd": case["cmd"], "args": case["args"] }),
            "{line}"
        );
        assert_eq!(json!(commands::args_hash(&[input])), case["hash"], "{line}");
    }
}

#[test]
fn positional_branch_names_are_not_the_global_flag() {
    for (s, branch) in [
        ("merge side", None),
        ("branch archive side", None),
        ("--branch x merge side", Some("x")),
        ("merge side --branch x", Some("x")),
    ] {
        let cli = parse(args(s)).unwrap();
        assert_eq!(cli.globals.branch.as_deref(), branch, "{s}");
    }
}

#[test]
fn try_takes_a_name_or_keep_or_drop() {
    for (s, name, sub) in [
        ("try", None, false),
        ("try scratch", Some("scratch"), false),
        ("try keep", None, true),
        ("try drop", None, true),
    ] {
        match parse(args(s)).unwrap().command {
            Some(Cmd::Try(a)) => {
                assert_eq!((a.name.as_deref(), a.sub.is_some()), (name, sub), "{s}")
            }
            other => panic!("{s}: {other:?}"),
        }
    }
    assert_eq!(parse(args("try a keep")).unwrap_err().code, "USAGE");
}

#[test]
fn colour_is_never_used() {
    assert_eq!(
        configure(Cli::command()).get_color(),
        clap::ColorChoice::Never
    );
}

#[test]
fn help_flags_are_usage_errors() {
    for s in ["--help", "clip insert --help", "-h", "--version", "clip"] {
        assert_eq!(parse(args(s)).unwrap_err().code, "USAGE", "{s}");
    }
}

/// CLI-1 (D3): every command, walked through the registry, either honours `--dry-run` and
/// `--idem-key` or refuses them with `USAGE` before anything is sent.
#[test]
fn every_command_refuses_the_global_flags_it_cannot_honour() {
    let commands: Vec<_> = registry::commands().collect();
    assert_eq!(SAMPLES.len(), commands.len());
    for (sample, command) in SAMPLES.iter().zip(commands) {
        for (flag, line, refused) in [
            (
                "dry-run",
                format!("--dry-run {sample}"),
                !command.write
                    && command.mutates
                    && !flag_guard::PLANS_DRY_RUN.contains(&command.name),
            ),
            (
                "idem-key",
                format!("--idem-key k1 {sample}"),
                !flag_guard::honours_idem_key(command),
            ),
        ] {
            let (cli, name, _) =
                parse_named(args(&line)).unwrap_or_else(|e| panic!("{line}: {e:?}"));
            match flag_guard::check(&cli.globals, name.as_deref()) {
                Ok(()) => assert!(!refused, "{line} must be refused"),
                Err(e) => {
                    assert!(refused, "{line} must be accepted: {e:?}");
                    assert_eq!(e.code, "USAGE", "{line}");
                    assert_eq!(e.details["flag"], flag, "{line}");
                }
            }
        }
    }
    // The audit's cases, by name: each refuses both before any backend is selected.
    for line in [
        "project rebuild",
        "project takeover",
        "project compact",
        "cache gc --to 1.5",
        "job cancel 01job",
        "agent spawn --role fixer --brief fix",
        "plugin install @acme/fonts",
        "library scan raw",
        "agent stop 01s",
    ] {
        for flags in ["--dry-run", "--idem-key k1"] {
            let e = run(args(&format!("{flags} {line}"))).expect_err(line);
            assert_eq!(e.code, "USAGE", "{flags} {line}: {e:?}");
        }
    }
    // `fin render` plans a dry run itself (its preflight); a key it cannot honour.
    let (cli, name, _) = parse_named(args("--dry-run render")).unwrap();
    assert!(flag_guard::check(&cli.globals, name.as_deref()).is_ok());
    let e = run(args("--idem-key k1 render")).expect_err("render takes no key");
    assert_eq!(e.code, "USAGE");
    // The review writes whose RPCs take no key refuse it (review: a repeated comment was a
    // second comment); `review merge` sends it as its `idemKey`.
    for line in [
        "review request --title t",
        "review refresh r1",
        "review comment r1 hello",
        "review decide r1 --accept tx1",
        "review close r1 --dismissed",
    ] {
        let e = run(args(&format!("--idem-key k1 {line}"))).expect_err(line);
        assert_eq!(e.code, "USAGE", "{line}: {e:?}");
        assert_eq!(e.details["flag"], "idem-key", "{line}");
    }
    let (cli, name, _) = parse_named(args("--idem-key k1 review merge r1")).unwrap();
    assert!(flag_guard::check(&cli.globals, name.as_deref()).is_ok());
}

/// CLI-8: `--help` is the help of what it follows, exit 0, never `USAGE`.
#[test]
fn help_flags_answer_the_help_of_their_command() {
    let doc = run(args("clip insert --help")).unwrap();
    assert_eq!(doc["commands"][0]["name"], "clip.insert", "{doc}");
    let doc = run(args("--project d job -h")).unwrap();
    assert_eq!(doc["group"], "job", "{doc}");
    assert!(run(args("--help")).unwrap()["commands"].is_array());
    // After `--` it is an argument, not a flag.
    assert!(help_for(&args("caption set-text cap1 -- --help")).is_none());
}

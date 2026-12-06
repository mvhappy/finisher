//! Kernel workflow step arguments (fc §3.9; plan 8L Task 12, Decision 10): each step admits the
//! closed set of payload fields its `fin` command can send, in the combinations it sends them
//! (`workflow::steps::KERNEL_STEP_ARGS`); what the run supplies is never stated.

use std::collections::BTreeSet;

use fin_plugin_api::workflow::steps::{KERNEL_STEP_ARGS, KERNEL_STEPS, RESERVED_STEP_ARGS};
use serde_json::{Value, json};

use crate::workflow_steps::{one, plugin_with_steps, run};

/// `fields` of kernel step `cmd`, each a literal.
fn step(cmd: &str, fields: &[&str]) -> Value {
    let args: serde_json::Map<String, Value> =
        fields.iter().map(|f| (f.to_string(), json!("x"))).collect();
    plugin_with_steps(json!([{ "run": cmd, "args": args }]))
}

fn reasons(v: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = run(v)
        .unwrap_err()
        .iter()
        .map(|e| {
            let arg = e.details["arg"].as_str().unwrap_or("").to_string();
            (e.reason().unwrap_or("").to_string(), arg)
        })
        .collect();
    out.sort();
    out
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn kernel_step_args_are_closed_per_step() {
    let names: Vec<&str> = KERNEL_STEP_ARGS.iter().map(|(c, _)| *c).collect();
    assert_eq!(
        names, KERNEL_STEPS,
        "one KERNEL_STEP_ARGS entry per step, in order"
    );
    // What the run supplies is the run's: no step admits it, but `review.comment`'s `txId`,
    // which names the transaction commented on.
    let mut subjects = Vec::new();
    for (cmd, set) in KERNEL_STEP_ARGS {
        let admitted: BTreeSet<&str> = set
            .forms
            .iter()
            .flat_map(|f| f.iter())
            .chain(set.optional)
            .copied()
            .collect();
        for f in set.run {
            assert!(RESERVED_STEP_ARGS.contains(f), "{cmd}: run field {f}");
            assert!(
                !admitted.contains(f),
                "{cmd}: {f} is the run's and the step's"
            );
        }
        subjects.extend(
            admitted
                .iter()
                .filter(|f| RESERVED_STEP_ARGS.contains(f))
                .map(|f| (*cmd, *f)),
        );
        // Every form, with or without the optional fields, is accepted; a field outside the
        // set is not, and what the run supplies is reserved.
        for form in set.forms {
            let mut fields = form.to_vec();
            assert!(
                run(&step(cmd, &fields)).is_ok(),
                "{cmd} {fields:?}: {:?}",
                run(&step(cmd, &fields))
            );
            fields.extend_from_slice(set.optional);
            assert!(
                run(&step(cmd, &fields)).is_ok(),
                "{cmd} {fields:?}: {:?}",
                run(&step(cmd, &fields))
            );
            fields.push("notAField");
            assert_eq!(
                reasons(&step(cmd, &fields)),
                pairs(&[("unknownStepArg", "notAField")]),
                "{cmd}"
            );
            for r in RESERVED_STEP_ARGS.iter().filter(|r| !admitted.contains(*r)) {
                let mut fields = form.to_vec();
                fields.push(r);
                assert_eq!(
                    reasons(&step(cmd, &fields)),
                    pairs(&[("reservedStepArg", r)]),
                    "{cmd}"
                );
            }
        }
    }
    assert_eq!(subjects, [("review.comment", "txId")]);
    assert!(RESERVED_STEP_ARGS.contains(&"idemKey"));

    // A field its CLI fills in (the branch from `fin-config.json` after a `branch.list`, a wait
    // budget, an operation-selecting constant) is stated.
    for (cmd, given, missing) in [
        ("asset.hash", &["asset"][..], "branch"),
        ("branch.new", &["name"][..], "from"),
        ("checkpoint", &["name"][..], "branch"),
        ("merge", &["from"][..], "into"),
        ("review.request", &["title"][..], "source"),
        ("agent.wait", &["ids"][..], "timeoutMs"),
        (
            "analysis.marks",
            &["fromMs", "ref", "set", "toMs"][..],
            "maxMarks",
        ),
        ("branch.archive", &["branch"][..], "archived"),
        ("branch.ls", &[][..], "all"),
        ("diagnostics.purge", &[][..], "selector"),
    ] {
        let v = step(cmd, given);
        assert_eq!(reasons(&v), pairs(&[("missingStepArg", missing)]), "{cmd}");
        let e = one(&v);
        assert_eq!(
            e.path(),
            Some("/contributes/workflows/0/steps/0/args"),
            "{cmd}"
        );
        assert_eq!(e.details["command"], cmd);
    }
    // `asset hash --wait` sends fin's own budget: `wait` comes with `timeoutMs`, never the
    // server's default.
    let v = step("asset.hash", &["asset", "branch", "wait"]);
    assert_eq!(reasons(&v), pairs(&[("missingStepArg", "timeoutMs")]));
    // `fin branch rename` never archives: `archived` is `branch.archive`'s.
    let v = step("branch.rename", &["branch", "archived"]);
    assert_eq!(
        reasons(&v),
        pairs(&[("missingStepArg", "name"), ("unknownStepArg", "archived")])
    );
    let v = step("branch.rename", &["archived", "branch", "name"]);
    assert_eq!(reasons(&v), pairs(&[("unknownStepArg", "archived")]));
    assert_eq!(
        one(&v).path(),
        Some("/contributes/workflows/0/steps/0/args/archived")
    );
    let v = step("branch.archive", &["archived", "branch", "name"]);
    assert_eq!(reasons(&v), pairs(&[("unknownStepArg", "name")]));
    // `review.comment`'s `txId` is the commented transaction, not the run's.
    assert!(run(&step("review.comment", &["body", "itemId", "txId"])).is_ok());
    let v = step("review.comment", &["body", "itemId", "projectId"]);
    assert_eq!(reasons(&v), pairs(&[("reservedStepArg", "projectId")]));
    // Exclusive forms: one job or all of them, never both.
    let v = step("job.pause", &["all", "job"]);
    let e = one(&v);
    assert_eq!(e.reason(), Some("stepArgCombination"));
    assert_eq!(e.details["args"], json!(["all", "job"]));
    assert_eq!(e.details["command"], "job.pause");
    let v = step("drop", &["drops", "from", "into", "undrops"]);
    assert_eq!(one(&v).reason(), Some("stepArgCombination"));
    let v = step("job.pause", &[]);
    assert_eq!(reasons(&v), pairs(&[("missingStepArg", "job")]));

    // Stated by a literal, a parameter or an earlier step's output: accepted.
    let stated = plugin_with_steps(json!([
        { "run": "branch.new", "args": { "name": "b", "from": "main" } },
        { "run": "asset.hash", "args": { "asset": "a1", "branch": { "$ref": "steps.0.branch" } } }
    ]));
    assert!(run(&stated).is_ok(), "{:?}", run(&stated));
    // A plugin command's arguments are its own schema's, not a kernel RPC's.
    let plugin_arg = plugin_with_steps(json!([
        { "run": "plugin:@acme/glue/make-item", "args": { "projectId": "p" } }
    ]));
    assert!(run(&plugin_arg).is_ok(), "{:?}", run(&plugin_arg));
}

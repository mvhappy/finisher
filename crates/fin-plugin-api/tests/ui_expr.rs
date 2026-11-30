//! The expression form and the host context (plan 8K Task 2, Decision 3; first-class spec §5.4,
//! §5.13): JSON, not a string grammar (`{"path": …}`, comparisons, `and`/`or`/`not`, literals),
//! at most 32 nodes and depth 8, over a closed table of host-context paths; live sources are a
//! table of their own that an expression never reads. `tests/data/ui-expr.json` is the golden
//! table the TypeScript twin (`packages/contracts/src/ui-expr.ts`) is held to as well.

use std::collections::BTreeMap;

use fin_plugin_api::manifest::ui::context::{self, CONTEXT_PATHS, LIVE_SOURCES, PathClass};
use fin_plugin_api::manifest::ui::expr::{
    self, Expr, ExprOp, ExprProblem, HostContext, MAX_EXPR_DEPTH, MAX_EXPR_NODES,
};
use serde_json::{Value, json};

const GOLDEN: &str = include_str!("data/ui-expr.json");

fn golden() -> Value {
    serde_json::from_str(GOLDEN).unwrap()
}

fn problem(v: Value) -> Option<(ExprProblem, String)> {
    Expr::new(v).check().err().map(|e| (e.problem, e.at))
}

/// `not` nested `n` times around `true`: `n + 1` nodes, depth `n + 1`.
fn nots(n: usize) -> Value {
    (0..n).fold(json!(true), |e, _| json!({ "not": e }))
}

#[test]
fn expr_rejects_calls_and_arithmetic() {
    // No calls, loops or arithmetic: only paths, comparisons, `and`/`or`/`not` and literals.
    for op in [
        "call", "fn", "add", "sub", "mul", "div", "mod", "+", "-", "*", "/", "if", "map", "concat",
        "in", "len",
    ] {
        let e = json!({ op: [1, 2] });
        assert_eq!(
            problem(e.clone()),
            Some((ExprProblem::Operator, String::new())),
            "{e}"
        );
    }
    // Deep inside, at its pointer.
    assert_eq!(
        problem(json!({ "or": [false, { "not": { "add": [1, 2] } }] })),
        Some((ExprProblem::Operator, "/or/1/not".into()))
    );
    // A string is a literal, never parsed as an expression.
    assert_eq!(problem(json!("selection.count + 1")), None);
    assert_eq!(
        eval(&json!("selection.count > 1")),
        json!("selection.count > 1")
    );
    // The closed operator set.
    let ops: Vec<&str> = ExprOp::ALL.iter().map(|o| o.name()).collect();
    assert_eq!(
        ops,
        [
            "path", "eq", "ne", "lt", "le", "gt", "ge", "and", "or", "not"
        ]
    );
    for op in ExprOp::ALL {
        assert_eq!(serde_json::to_value(op).unwrap(), json!(op.name()));
    }
}

#[test]
fn expr_limits_nodes_and_depth() {
    assert_eq!((MAX_EXPR_NODES, MAX_EXPR_DEPTH), (32, 8));
    assert_eq!(problem(nots(MAX_EXPR_DEPTH - 1)), None);
    let deep = "/not".repeat(MAX_EXPR_DEPTH);
    assert_eq!(
        problem(nots(MAX_EXPR_DEPTH)),
        Some((ExprProblem::Depth, deep))
    );
    let wide = |n: usize| json!({ "and": vec![json!(true); n] });
    assert_eq!(problem(wide(MAX_EXPR_NODES - 1)), None);
    assert_eq!(
        problem(wide(MAX_EXPR_NODES)),
        Some((ExprProblem::Nodes, format!("/and/{}", MAX_EXPR_NODES - 1)))
    );
    // A path counts as one node, its string none.
    let paths = json!({ "or": vec![json!({ "path": "playhead" }); MAX_EXPR_NODES - 1] });
    assert_eq!(problem(paths), None);
    // The error names the limit.
    let e = Expr::new(wide(MAX_EXPR_NODES)).check().unwrap_err();
    assert!(e.message.contains("32"), "{}", e.message);
}

#[test]
fn expr_paths_are_the_host_context_table() {
    for p in [
        "selection.kinds",
        "selection.count",
        "selection.ids",
        "playhead",
        "project.id",
        "branch.id",
        "jobs.media.render.progress",
        "jobs.plugin.command.progress",
        "artifact.scenes.present",
        "artifact.@acme/vision:faces.present",
        "settings.mode",
        "settings.look.strength",
        "slot.@acme/look:grade",
        "slot.@acme/look:grade/levels/0",
        "slot.@acme/look:grade/a~1b",
    ] {
        assert_eq!(context::classify(p), Some(PathClass::Context), "{p}");
        assert_eq!(problem(json!({ "path": p })), None, "{p}");
    }
    for p in [
        "transport.time",
        "transport.playing",
        "audio.levels.master",
        "audio.levels.t3",
        "audio.levels.t12_7kq3",
        "job.progress",
        "render.progress",
    ] {
        assert_eq!(context::classify(p), Some(PathClass::Live), "{p}");
    }
    for p in [
        "",
        "selection",
        "selection.foo",
        "playhead.x",
        "jobs.progress",
        "jobs..progress",
        "jobs.Media.progress",
        "artifact.present",
        "artifact.@acme:faces.present",
        // An artifact kind is one `ArtifactKind::parse` reads: a built-in's name or a pack's.
        "artifact.nope.present",
        "artifact.Scenes.present",
        "settings.",
        "settings.Mode",
        "slot.look",
        "slot.@acme/look:grade/a~2",
        "slot.@acme/look:grade.levels",
        "audio.levels",
        "audio.levels.track",
        // A track id is fin-core's: `t<digits>`, tagged by four Crockford characters.
        "audio.levels.t12_a",
        "audio.levels.t12_7KQ3x",
        "audio.levels.tl3",
        "audio.levels.t",
        "transport",
        "secret.value",
    ] {
        assert_eq!(context::classify(p), None, "{p:?}");
        assert_eq!(
            problem(json!({ "path": p })),
            Some((ExprProblem::Path, "/path".into())),
            "{p:?}"
        );
    }
    // The tables as exported, in order.
    assert_eq!(
        CONTEXT_PATHS,
        [
            "selection.kinds",
            "selection.count",
            "selection.ids",
            "playhead",
            "project.id",
            "branch.id",
            "jobs.<kind>.progress",
            "artifact.<kind>.present",
            "settings.<key>",
            "slot.<qualified><pointer>",
        ]
    );
    assert_eq!(
        LIVE_SOURCES,
        [
            "transport.time",
            "transport.playing",
            "audio.levels.<track|master>",
            "job.progress",
            "render.progress",
        ]
    );
}

#[test]
fn expr_never_reads_a_live_source() {
    // Live sources are drawn by the host and never evaluated (fc §5.13): not in `when`.
    for p in ["transport.time", "audio.levels.master", "job.progress"] {
        assert_eq!(
            problem(json!({ "and": [true, { "path": p }] })),
            Some((ExprProblem::LiveSource, "/and/1/path".into())),
            "{p}"
        );
    }
}

fn eval(e: &Value) -> Value {
    let ctx: BTreeMap<String, Value> = serde_json::from_value(golden()["context"].clone()).unwrap();
    expr::eval(&Expr::new(e.clone()), &ctx)
}

#[test]
fn expr_eval_golden() {
    let g = golden();
    let ctx: BTreeMap<String, Value> = serde_json::from_value(g["context"].clone()).unwrap();
    // Every context path the table uses is one of the host's.
    for p in ctx.keys() {
        assert_eq!(context::classify(p), Some(PathClass::Context), "{p}");
    }
    let cases = g["eval"].as_array().unwrap();
    assert!(cases.len() >= 40);
    for c in cases {
        let e = Expr::new(c["expr"].clone());
        assert_eq!(e.check(), Ok(()), "{}", c["expr"]);
        assert_eq!(expr::eval(&e, &ctx), c["value"], "{}", c["expr"]);
    }
    for c in g["check"].as_array().unwrap() {
        let got = Expr::new(c["expr"].clone()).check().err();
        let want: Option<ExprProblem> = serde_json::from_value(c["problem"].clone()).unwrap();
        assert_eq!(got.as_ref().map(|e| e.problem), want, "{}", c["expr"]);
        if let Some(e) = got {
            assert_eq!(json!(e.at), c["at"], "{}", c["expr"]);
        }
    }
    // A `Map` is a host context too, and `HostContext` is object safe.
    let map: serde_json::Map<String, Value> = serde_json::from_value(g["context"].clone()).unwrap();
    let dyn_ctx: &dyn HostContext = &map;
    assert_eq!(
        expr::eval(&Expr::new(json!({ "path": "playhead" })), dyn_ctx),
        json!(12.5)
    );
}

#[test]
fn truthiness_is_the_twins() {
    for (v, t) in [
        (json!(null), false),
        (json!(false), false),
        (json!(0), false),
        (json!(0.0), false),
        (json!(""), false),
        (json!([]), false),
        (json!({}), false),
        (json!(true), true),
        (json!(-1), true),
        (json!(" "), true),
        (json!([0]), true),
        (json!({ "a": null }), true),
    ] {
        assert_eq!(expr::truthy(&v), t, "{v}");
    }
}

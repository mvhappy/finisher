//! The `view` shader check and its per-window budget (plan 8H Task 4; fc §5.13; judge ruling 14).

use fin_plugin_api::stage_abi::PassDecl;
use fin_plugin_api::stage_abi::prelude::{Bound, Picture, StageRole, StageShape, bindings};
use fin_plugin_api::stage_abi::view::{
    VIEW_PASSES_PER_WINDOW, VIEW_PERMISSION, ViewPane, validate_view, views_within_budget,
};
use fin_plugin_api::{Permission, Risk};

const FALSE_COLOUR: &str = "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    let c = textureLoad(source, vec2i(p.xy), 0);\n    let y = dot(c.rgb, vec3f(0.2126, 0.7152, 0.0722));\n    return vec4f(y, 1.0 - y, stage.params[0].x, 1.0) * c.a;\n}\n";

fn one(entry: &str) -> Vec<PassDecl> {
    vec![PassDecl {
        entry: entry.into(),
        size: Default::default(),
    }]
}

#[test]
fn view_shader_validated_as_single_pass() {
    let m = validate_view(FALSE_COLOUR, &one("main"), 1).unwrap();
    assert_eq!(m.reads.len(), 1);
    assert!(m.reads[0].contains(&Bound::Picture(Picture::Source)));
    // Binding 1 is the frame, and nothing else is bound.
    let b = bindings(&StageShape {
        role: StageRole::View,
        params: 1,
        passes: 1,
        textures: 0,
        inputs: 0,
    });
    let names: Vec<&str> = b.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["stage", "source"]);
    // Its permission is the shader's own install risk: `gpu`, no `media:read`.
    assert_eq!(VIEW_PERMISSION, Permission::Gpu);
    assert_eq!(fin_plugin_api::risks(&[VIEW_PERMISSION])[0].1, Risk::Medium);
    // The checks of any pack shader hold: a derivative is refused.
    let derivative = FALSE_COLOUR.replace("stage.params[0].x", "dpdx(p.x)");
    let errs = validate_view(&derivative, &one("main"), 1).unwrap_err();
    assert_eq!(errs[0].reason, "stageSource");
    assert_eq!(errs[0].line, Some(5));
}

#[test]
fn view_multi_pass_refused() {
    let two = vec![
        PassDecl {
            entry: "main".into(),
            size: Default::default(),
        },
        PassDecl {
            entry: "main".into(),
            size: Default::default(),
        },
    ];
    let errs = validate_view(FALSE_COLOUR, &two, 1).unwrap_err();
    assert_eq!(
        errs.iter()
            .map(|e| (e.reason, e.pointer.as_str()))
            .collect::<Vec<_>>(),
        [("stagePasses", "/passes")]
    );
    let level = vec![PassDecl {
        entry: "main".into(),
        size: fin_plugin_api::manifest::media::PassSize::Level(1),
    }];
    let errs = validate_view(FALSE_COLOUR, &level, 1).unwrap_err();
    assert_eq!(
        errs.iter()
            .map(|e| (e.reason, e.pointer.as_str()))
            .collect::<Vec<_>>(),
        [("stagePasses", "/passes/0/size")]
    );
    assert!(validate_view(FALSE_COLOUR, &[], 1).is_err());
}

#[test]
fn view_reading_beyond_frame_refused() {
    // A view has the frame only: no stage input, chain, pass, texture or asset to read.
    for other in ["input", "chain", "side_a", "pass_0", "texture_0", "asset_0"] {
        let src = FALSE_COLOUR.replace("textureLoad(source,", &format!("textureLoad({other},"));
        let errs = validate_view(&src, &one("main"), 1).unwrap_err();
        assert_eq!(errs.len(), 1, "{other}: {errs:?}");
        assert_eq!(errs[0].reason, "stageSource", "{other}");
        assert_eq!(errs[0].line, Some(3), "{other}");
    }
    // Nor may it bind a picture of its own.
    let src = format!("@group(0) @binding(2) var other: texture_2d<f32>;\n{FALSE_COLOUR}");
    let errs = validate_view(&src, &one("main"), 1).unwrap_err();
    assert_eq!(errs[0].reason, "stageBinding");
}

#[test]
fn view_budget_is_eight() {
    assert_eq!(VIEW_PASSES_PER_WINDOW, 8);
    let panes: Vec<ViewPane> = (0..8)
        .map(|i| ViewPane {
            id: format!("v{i}"),
            visible: true,
        })
        .collect();
    let b = views_within_budget(&panes);
    assert_eq!(b.drawn.len(), 8);
    assert!(b.skipped.is_empty());
}

#[test]
fn hidden_panes_not_counted() {
    let panes: Vec<ViewPane> = (0..12)
        .map(|i| ViewPane {
            id: format!("v{i}"),
            visible: i % 3 != 0,
        })
        .collect();
    // 8 of the 12 are visible: all draw, the 4 hidden neither draw nor count.
    let b = views_within_budget(&panes);
    assert_eq!(b.drawn, ["v1", "v2", "v4", "v5", "v7", "v8", "v10", "v11"]);
    assert!(b.skipped.is_empty());
}

#[test]
fn views_over_budget_skipped_in_pane_order_with_notice() {
    let panes: Vec<ViewPane> = (0..11)
        .map(|i| ViewPane {
            id: format!("v{i}"),
            visible: i != 2,
        })
        .collect();
    let b = views_within_budget(&panes);
    assert_eq!(b.drawn, ["v0", "v1", "v3", "v4", "v5", "v6", "v7", "v8"]);
    let skipped: Vec<&str> = b.skipped.iter().map(|s| s.pane.as_str()).collect();
    assert_eq!(skipped, ["v9", "v10"]);
    for s in &b.skipped {
        assert!(s.notice.contains("8 views"), "{}", s.notice);
        // A pass count, never a cost bound (ruling 14's review note).
        assert!(!s.notice.contains("cost"), "{}", s.notice);
    }
}

#[test]
fn view_budget_exported_to_ts() {
    let mut g = schemars::SchemaGenerator::default();
    fin_plugin_api::schema::register_schemas(&mut g);
    let defs = g.take_definitions(true);
    assert_eq!(defs["ViewPassesPerWindow"]["const"], VIEW_PASSES_PER_WINDOW);
    let ts = include_str!("../../../packages/core-types/src/generated/index.ts");
    assert!(
        ts.contains("export type ViewPassesPerWindow = 8;"),
        "run `pnpm regen`"
    );
}

#[test]
fn view_interface_matches_host_vertex_stage() {
    // A view's fragment entry gets position only and writes one vec4<f32> at @location(0).
    for bad in [
        FALSE_COLOUR.replace(
            "@builtin(position) p: vec4f",
            "@builtin(position) p: vec4f, @location(0) uv: vec2f",
        ),
        FALSE_COLOUR.replace("-> @location(0) vec4f", "-> @location(2) vec4f"),
    ] {
        let errs = validate_view(&bad, &one("main"), 1).unwrap_err();
        assert_eq!(
            errs.iter().map(|e| e.reason).collect::<Vec<_>>(),
            ["stageSource"],
            "{bad}"
        );
        assert_eq!(errs[0].entry.as_deref(), Some("main"));
        assert_eq!(errs[0].line, Some(2));
    }
}

#[test]
fn interface_problem_located_at_the_entry_not_a_comment() {
    // A comment naming `fn main(` before the entry does not take the diagnostic's place.
    let src = format!(
        "// fn main() is below\n/* fn main(x: f32) */\n{}",
        FALSE_COLOUR.replace("-> @location(0) vec4f", "-> @location(2) vec4f")
    );
    let errs = validate_view(&src, &one("main"), 1).unwrap_err();
    assert_eq!(errs[0].reason, "stageSource");
    assert_eq!(
        (errs[0].line, errs[0].column),
        (Some(4), Some(1)),
        "{errs:?}"
    );
}

#[test]
fn line_comment_ends_at_every_line_break() {
    // Naga ends a line comment at any of these; the entry after one keeps its location.
    let entry = "@fragment fn main(@builtin(position) p: vec4f) -> @location(2) vec4f {\n    return textureLoad(source, vec2i(p.xy), 0);\n}\n";
    for brk in [
        "\r", "\r\n", "\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}",
    ] {
        let prefix = format!("// comment{brk}@fragment ");
        let src = format!("// comment{brk}{entry}");
        let errs = validate_view(&src, &one("main"), 1).unwrap_err();
        assert_eq!(errs[0].reason, "stageSource", "{brk:?}: {errs:?}");
        let column = if brk == "\r\n" {
            Some(11)
        } else {
            Some(u32::try_from(prefix.len()).unwrap() + 1)
        };
        let line = if brk == "\r\n" { Some(2) } else { Some(1) };
        assert_eq!(
            (errs[0].line, errs[0].column),
            (line, column),
            "{brk:?}: {errs:?}"
        );
    }
}

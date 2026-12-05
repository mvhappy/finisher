//! The `view` shader check and its per-window budget (fc §5.13; plan 8H Task 4; judge ruling 14).
//!
//! A `view {shader, source: preview | item, params}` is a kernel-run pass of a pack shader on the
//! stage ABI over the current frame, drawn by the client's compositor into a pane. Its shader is
//! validated as any pack entry ([`validate_source`]) with the role [`StageRole::View`]: exactly
//! one `same` pass, whose only picture is `source` (the frame); it declares no resource and
//! reads nothing else, and nothing is read back to plugin code, so it needs no `media:read`: its
//! permission is the shader's own install risk, [`VIEW_PERMISSION`].
//!
//! [`VIEW_PASSES_PER_WINDOW`] counts single-pass views a window draws per frame. It counts
//! passes; it does not bound what one shader costs (the render workers' GPU watchdog does, and
//! 8H Task 40 measures the number). [`views_within_budget`] is the one rule every drawer calls.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use super::passes::{PassDecl, check_counts};
use super::prelude::{StageRole, StageShape};
use super::validate::{StageModule, StageProblem, validate_source};
use crate::manifest::media::PassSize;
use crate::permission::Permission;

/// Single-pass views one window draws per frame (ruling 14; Task 40 may raise it to 16, never
/// lower it). Hidden panes do not count.
pub const VIEW_PASSES_PER_WINDOW: usize = 8;

/// The permission a view's shader carries: its own install risk, no readback.
pub const VIEW_PERMISSION: Permission = Permission::Gpu;

/// [`VIEW_PASSES_PER_WINDOW`] as a type for `@finisher/core-types` (`ViewPassesPerWindow = 8`),
/// for sub-project 9's drawer and 8K's console.
pub struct ViewPassesPerWindow;

impl JsonSchema for ViewPassesPerWindow {
    fn schema_name() -> Cow<'static, str> {
        "ViewPassesPerWindow".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Single-pass views one window draws per frame (fc §5.13, plan 8H ruling 14): a pass count, not a cost bound.",
            "type": "integer",
            "const": VIEW_PASSES_PER_WINDOW,
        })
    }
}

/// What a view runs over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ViewSource {
    /// The current preview frame.
    Preview,
    /// The selected item's own picture.
    Item,
}

/// Validates a view's shader `source` with `params` parameters and `passes` (exactly one, `same`).
pub fn validate_view(
    source: &str,
    passes: &[PassDecl],
    params: usize,
) -> Result<StageModule, Vec<StageProblem>> {
    let mut out = check_counts(passes.len(), params);
    if passes.len() > 1 {
        out.push(StageProblem::new(
            "stagePasses",
            "/passes",
            format!("{} passes: a view runs one", passes.len()),
        ));
    }
    if let Some(p) = passes.first()
        && p.size != PassSize::Same
    {
        out.push(
            StageProblem::new(
                "stagePasses",
                "/passes/0/size",
                format!("pass {}: a view's pass is `same` (frame-sized)", p.entry),
            )
            .entry(&p.entry),
        );
    }
    if !out.is_empty() {
        return Err(out);
    }
    let shape = StageShape {
        role: StageRole::View,
        params,
        passes: 1,
        textures: 0,
        inputs: 0,
    };
    validate_source(&shape, passes, source)
}

/// A view pane of one window, in pane order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewPane {
    pub id: String,
    /// A hidden pane draws nothing and does not count.
    pub visible: bool,
}

/// A view the budget skipped this frame, with the notice its pane shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewSkipped {
    pub pane: String,
    pub notice: String,
}

/// What a window draws: the visible views within the budget, in pane order, and the rest.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewBudget {
    pub drawn: Vec<String>,
    pub skipped: Vec<ViewSkipped>,
}

/// The budget rule: hidden panes do not count; the first [`VIEW_PASSES_PER_WINDOW`] visible
/// views draw, and every later one is skipped in pane order, each with a notice.
pub fn views_within_budget(panes: &[ViewPane]) -> ViewBudget {
    let mut b = ViewBudget::default();
    for p in panes.iter().filter(|p| p.visible) {
        if b.drawn.len() < VIEW_PASSES_PER_WINDOW {
            b.drawn.push(p.id.clone());
        } else {
            b.skipped.push(ViewSkipped {
                pane: p.id.clone(),
                notice: format!(
                    "not drawn: this window already draws {VIEW_PASSES_PER_WINDOW} views; \
                     hide another view to show this one"
                ),
            });
        }
    }
    b
}

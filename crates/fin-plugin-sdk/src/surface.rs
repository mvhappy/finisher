//! A surface's render ([`SurfaceCall`]; plan 8K Task 8, first-class spec §5.4): a `plugin.ui` v1
//! job names one of the manifest's surfaces (a status item's or pane's `id`) and carries the host
//! context its declared `dependsOn` reads (never a live source, §5.13); the plugin answers the
//! surface's state document, which the host checks against the surface's `state` schema and
//! 64 KiB. A render has no `net.fetch` (`EGRESS_DENIED {reason: surfaceJob}`): a surface that
//! needs the network calls one of the plugin's commands.

use fin_plugin_api::protocol::{PluginError, UiRender};
use serde_json::{Map, Value};

use crate::command::protocol;

/// One render: the surface's id, the host context (path → value) and the project and branch
/// it is on (a branch id).
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceCall {
    pub surface: String,
    pub context: Map<String, Value>,
    pub project: String,
    pub branch: String,
}

impl From<UiRender> for SurfaceCall {
    fn from(r: UiRender) -> SurfaceCall {
        SurfaceCall {
            surface: r.surface,
            context: r.context,
            project: r.project,
            branch: r.branch,
        }
    }
}

impl SurfaceCall {
    /// The value of host-context `path` (`null` when the surface does not declare it).
    pub fn get(&self, path: &str) -> &Value {
        self.context.get(path).unwrap_or(&Value::Null)
    }

    /// The answer to a surface this plugin does not implement (its manifest declares a `state`
    /// its code lacks): `PLUGIN_PROTOCOL {reason: unknownSurface, surface}`.
    pub fn unknown(&self) -> PluginError {
        protocol(
            "unknownSurface",
            format!(
                "the plugin does not implement the surface {:?}",
                self.surface
            ),
        )
        .with("surface", self.surface.clone())
    }
}

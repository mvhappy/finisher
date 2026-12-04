//! What a plugin usually needs: `use fin_plugin_sdk::prelude::*;`.

pub use crate::analyzer::{AnalyzerCall, ProgressSink};
pub use crate::command::{CommandCall, Plugin, cancelled};
pub use crate::file_command::FileCall;
pub use crate::hook::HookCall;
pub use crate::host::{Host, HttpResponse, http_get};
pub use crate::model::Op;
pub use crate::roots::FileMode;
pub use crate::surface::SurfaceCall;
pub use crate::{
    AnalyzeResult, AnalyzeRun, ArtifactOut, CommandOut, FileOutput, FileReceipt, FileResult,
    FileRun, FileTx, Header, HookEvent, HookReply, HookRequest, HttpMethod, HttpRequest, Level,
    PluginContext, PluginError, ProgressUnit, codes,
};
pub use serde_json::{Value, json};

//! `Registry.uiSelection` (8K Task 4; first-class spec §4.3, §5.6, §5.7): the consumer of 8I's
//! class-V keys `ui.theme` and `ui.layout`. finisherd resolves the keys' values through its layers
//! (`src/customise/resolve.ts`) and asks here which installed theme and layout they name
//! (`plugins/ui/appearance.ts`); the packs are read from their store folders
//! ([`super::host::ui_selection`]).

use fin_plugin_api::manifest::ui::selection::UiSelectionRequest;
use napi::bindgen_prelude::*;
use napi_derive::napi;

use super::{Registry, bad_request, host, on_worker};
use crate::encode;

#[napi]
impl Registry {
    /// The theme and layout for a `UiSelectionRequest` JSON; resolves to the `UiSelection` JSON.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn ui_selection<'e>(&self, env: &'e Env, req_json: String) -> Result<Object<'e>> {
        let inner = self.inner.clone();
        on_worker(env, &self.worker, move || {
            let req: UiSelectionRequest = serde_json::from_str(&req_json)
                .map_err(|e| bad_request("the UI selection request", e))?;
            encode(&host::ui_selection(&inner.base, &req))
        })
    }
}

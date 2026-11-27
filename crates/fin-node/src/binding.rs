//! `Engine.bind` (U2 stage 3 Task 11; spec 4 §4.9.3 "Bound sessions"): a session's binding of
//! a branch (`fin_store::Store::bind`), held by a JS `Binding` until its `release()` or its
//! garbage collection. finisherd binds each live writer session's root branch.

use std::sync::Mutex;

use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::engine::{Engine, Shared, State, lock, with_store};
use crate::{guarded, reject};

/// A session's binding of one branch: while it lives the branch's lease, when this server
/// holds it, is kept from its idle release. It acquires nothing.
#[napi]
pub struct Binding {
    guard: Mutex<Option<fin_store::Binding>>,
}

#[napi]
impl Binding {
    /// Ends the binding; a second call does nothing. Garbage collection ends it too, and it may
    /// outlive its engine (a release after `close` is harmless).
    #[napi(catch_unwind)]
    pub fn release(&self) {
        lock(&self.guard).take();
    }
}

/// `bind`'s short call: the branch resolved and bound under the store, on the libuv pool.
pub struct BindTask {
    shared: Shared,
    branch: String,
}

impl Task for BindTask {
    type Output = fin_store::Binding;
    type JsValue = Binding;

    fn compute(&mut self) -> Result<fin_store::Binding> {
        let (shared, branch) = (&self.shared, self.branch.as_str());
        guarded(
            || with_store(shared, |s| s.bind(branch).map_err(reject)),
            || {
                let mut g = lock(&shared.state);
                if matches!(*g, State::Open(_)) {
                    *g = State::Panicked;
                }
            },
        )
    }

    fn resolve(&mut self, _env: Env, guard: fin_store::Binding) -> Result<Binding> {
        Ok(Binding {
            guard: Mutex::new(Some(guard)),
        })
    }
}

#[napi]
impl Engine {
    /// Binds a session to `branch` (an id, a name or `<name>#<id>`); resolves to a `Binding`.
    /// `BRANCH_NOT_FOUND` when it names no branch; `ENGINE_BUSY` during a long call.
    #[napi(catch_unwind, ts_return_type = "Promise<Binding>")]
    pub fn bind(&self, branch: String) -> AsyncTask<BindTask> {
        AsyncTask::new(BindTask {
            shared: self.inner.clone(),
            branch,
        })
    }
}

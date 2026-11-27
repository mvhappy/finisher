//! Session bindings (spec 4 §4.9.3 "Bound sessions"; U2 stage 3 Task 11): [`Store::bind`].
//!
//! A binding is a guard on the branch's activity signal ([`crate::lease::activity`]), which
//! the store keeps per branch for its whole life and hands to every lease of the branch. While
//! any binding of a branch lives, its lease is not idle-released (several writer sessions on
//! one branch each hold one, arch D42). A binding never acquires a lease: the branch's next
//! write does, as any write's, and the binding keeps that lease too. A bound lease is still
//! lost by evidence or the self-fence (and taken again at the next write). The guard holds no
//! reference to the store: it may be dropped after the store closed (a garbage-collected
//! session handle in fin-node).
//!
//! Session bindings only: finisherd binds each live sub-project 7 writer session's root. A
//! client's declaration that it edits a branch is not built (spec 4 §4.9.3; needs its own
//! design).

use crate::{Store, StoreError};

pub use crate::lease::activity::Binding;

impl Store {
    /// Binds a session to branch `r` (an id, an active name or `<name>#<id>`) until the guard
    /// is dropped: its lease, while this store holds it, is kept from its idle release.
    /// `BRANCH_NOT_FOUND` when `r` names no branch. Acquires nothing and touches no file.
    pub fn bind(&mut self, r: &str) -> Result<Binding, StoreError> {
        let id = self.resolve_branch(r)?;
        Ok(self.ctl.activity(&id).bind())
    }
}

impl Store {
    /// Test hook: the bindings alive on branch `r` now (0 for a branch that names none).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn bindings_for_test(&mut self, r: &str) -> u64 {
        let id = self.branch_or_raw(r);
        self.ctl.activity(&id).bindings()
    }
}

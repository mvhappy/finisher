//! [`OwnLost`]: our own newest claim beside a missing `lease.json` that no lease of this
//! server holds (module docs of [`super`]).

use super::super::Params;

/// `lease.json` is missing beside our own newest claim at `epoch`, and no lease of this
/// server holds it: this process held that epoch and lost it (`here`), or the server-data lock
/// is free, so no process of this server data holds a lease (an earlier run's claim). Others
/// see the folder as held; this server reports its lease as lost.
#[derive(Debug, Clone, Copy)]
pub(super) struct OwnLost {
    pub(super) epoch: u64,
    pub(super) here: bool,
}

impl OwnLost {
    /// What happened, for status and refusals.
    pub(super) fn what(self) -> String {
        if self.here {
            format!(
                "this server's lease at epoch {} was lost (lease.json was deleted)",
                self.epoch
            )
        } else {
            format!(
                "lease.json is missing beside this server's claim at epoch {} from an earlier run (no process of this server data holds a lease)",
                self.epoch
            )
        }
    }

    /// [`OwnLost::what`] and what comes next.
    pub(super) fn reason(self, p: &Params) -> String {
        if p.auto_takeover {
            format!(
                "{}; it is re-acquired once that claim is stale (~{} s)",
                self.what(),
                p.stale_after.as_secs()
            )
        } else {
            format!(
                "{}; on a sync folder `fin project takeover --confirm` re-takes it",
                self.what()
            )
        }
    }
}

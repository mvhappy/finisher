//! Whether a trusted generation holds every role its `targets` delegates (Finisher's layout;
//! review, codex; Fable ruling on #877). Out of `trusted.rs` for its size.

use super::{Trusted, TufError};

impl Trusted {
    /// Every role the trusted `targets` delegates is in the generation (`promoted_files` commits
    /// them, and a recovery keeps them), at the snapshot's version when there is a snapshot (a
    /// recovery's generation has none): one missing or of another version is a damaged store,
    /// never a publisher with no targets, which would read as no advisories (review, codex;
    /// Fable ruling on #877).
    pub(super) fn roles_whole(&self) -> Result<(), TufError> {
        let Some(targets) = &self.targets else {
            return Ok(());
        };
        let Some(d) = &targets.signed.delegations else {
            return Ok(());
        };
        for role in &d.roles {
            let meta = self
                .snapshot
                .as_ref()
                .and_then(|s| s.signed.meta.get(&format!("{}.json", role.name)));
            match self.roles.get(&role.name) {
                Some(r) if meta.is_none_or(|m| r.signed.version == m.version) => {}
                Some(r) => {
                    return Err(TufError::invalid(
                        "trustStore",
                        format!(
                            "the trusted role {} is version {}, not the {} the snapshot names",
                            role.name,
                            r.signed.version,
                            meta.map_or(0, |m| m.version.get())
                        ),
                    ));
                }
                None => {
                    return Err(TufError::invalid(
                        "trustStore",
                        format!("the trusted generation is missing the role {}", role.name),
                    ));
                }
            }
        }
        Ok(())
    }
}

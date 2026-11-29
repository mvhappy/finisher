//! The person's `fin` closed to the agent CLI tree on Windows (#189 option B).

use fin_core::CoreError;

/// Windows, a person's `fin` (no `FIN_CREDENTIAL`, so it may read `local.key`): this process,
/// its token and its threads closed to the user SID before the key is read, so the restricted
/// agent CLI tree cannot read it from this process's memory (#189 option B). A session's or a
/// hook's `fin` holds its own credential only and is left as it is.
pub(crate) fn harden() -> Result<(), CoreError> {
    #[cfg(windows)]
    if std::env::var_os("FIN_CREDENTIAL").is_none() {
        fin_sandbox::windows::harden::current_process().map_err(|e| {
            CoreError::new(
                "SANDBOX_UNAVAILABLE",
                format!("cannot protect this process before it reads the local key: {e}"),
            )
        })?;
    }
    Ok(())
}

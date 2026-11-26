//! The author the server stamps on a credential's records (`auth.whoami`, #339), asked once per
//! run, and the refusal a credential without `server.read` gets (keyed replays fail closed).

use fin_core::CoreError;
use serde_json::Value;

/// `auth.whoami`'s `author` (#339), asked through `ask` once: a valid answer is kept in `cell`,
/// an error is not (the next keyed lookup asks again). Without the field (an older server) it
/// is `None`; without a `principal` object, or with an empty or non-string `author`, refused.
pub(crate) fn stamped_author_once(
    cell: &std::cell::OnceCell<Option<String>>,
    ask: impl FnOnce() -> Result<Value, CoreError>,
) -> Result<Option<String>, CoreError> {
    if let Some(a) = cell.get() {
        return Ok(a.clone());
    }
    let answer = ask()?;
    let answered = answer
        .as_object()
        .filter(|o| o.get("principal").is_some_and(Value::is_object));
    let author = match answered.map(|o| o.get("author")) {
        Some(None) => None,
        Some(Some(Value::String(a))) if !a.is_empty() => Some(a.clone()),
        _ => {
            let why = "no principal, or an author that is not a non-empty string";
            return Err(crate::error_bounds::undecodable(
                "auth.whoami",
                why,
                &answer,
            ));
        }
    };
    Ok(cell.get_or_init(|| author).clone())
}

/// A credential without `server.read` cannot ask its author: its keyed replays fail closed.
pub(super) fn whoami_refused(e: CoreError) -> CoreError {
    if e.code == "SCOPE_DENIED" {
        e.with_fix("a keyed retry needs the credential's server.read scope (auth.whoami)")
    } else {
        e
    }
}

//! `media.templateCheck`'s test hooks (6D Task 24, feature `test-hooks`): a marker in the
//! template's animation JSON (`fin-test:templateCheck:<action>`, e.g. its `nm`) makes the check
//! end the ways a hostile template could, so finisherd's mapping is tested without a real
//! exploit: `crash` aborts (a thorvg crash: `TEMPLATE_INVALID {reason: crashed}`), `hang` sleeps
//! for good (`{reason: hung}` at the kind's timeout), `burst` lowers the address-space limit to
//! 512 MiB and allocates past it at once (`{reason: memory}`, Linux).

use std::time::Duration;

use fin_jobs::JobError;

const MARK: &[u8] = b"fin-test:templateCheck:";

/// Acts on the marker in `json`, if any (module docs); without one, the check goes on.
pub fn run(json: &[u8]) -> Result<(), JobError> {
    let Some(at) = json.windows(MARK.len()).position(|w| w == MARK) else {
        return Ok(());
    };
    let rest = &json[at + MARK.len()..];
    let action = &rest[..rest
        .iter()
        .position(|b| !b.is_ascii_alphanumeric())
        .unwrap_or(rest.len())];
    match action {
        b"crash" => std::process::abort(),
        b"hang" => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
        b"burst" if cfg!(target_os = "linux") => {
            crate::media::limit_address_space(512 << 20)?;
            let mut held: Vec<Vec<u8>> = Vec::new();
            loop {
                let mut chunk = vec![0u8; 64 << 20];
                chunk[0] = 1;
                held.push(std::hint::black_box(chunk));
            }
        }
        _ => Ok(()),
    }
}

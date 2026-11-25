//! `media.templateCheck`'s and `media.templateSizeCheck`'s test hooks (6D Task 24, #238; feature
//! `test-hooks`): a marker in the template's animation JSON (`fin-test:templateCheck:<action>`,
//! e.g. its `nm`) makes the check end the ways a hostile template could, so finisherd's mapping is
//! tested without a real exploit: `crash` aborts (a thorvg crash: `TEMPLATE_INVALID {reason:
//! crashed}`), `hang` sleeps for good (`{reason: hung}` at the kind's timeout), `burst` lowers the
//! address-space limit to 512 MiB and allocates past it at once (`{reason: memory}`, Linux).
//! `crashAtSide:<n>` aborts only a check drawn at side `n` or larger (a template that fails only at
//! large sizes); `reserve:<MiB>` reserves (never touches) that much address space and frees it, so
//! a check's own address-space limit is observable; `planLimit:<MiB>` lowers the frame's budget
//! ([`plan_limit`]).

use std::time::Duration;

use fin_jobs::JobError;

const MARK: &[u8] = b"fin-test:templateCheck:";

/// The marker's action and its `:<n>` argument, if any.
fn marker(json: &[u8]) -> Option<(&[u8], Option<u64>)> {
    let at = json.windows(MARK.len()).position(|w| w == MARK)?;
    let rest = &json[at + MARK.len()..];
    let word = |s: &[u8]| {
        s.iter()
            .position(|b| !b.is_ascii_alphanumeric())
            .unwrap_or(s.len())
    };
    let action = &rest[..word(rest)];
    let arg = rest[action.len()..]
        .strip_prefix(b":")
        .and_then(|s| std::str::from_utf8(&s[..word(s)]).ok()?.parse().ok());
    Some((action, arg))
}

/// The frame's budget a `planLimit:<MiB>` marker sets, if any.
pub fn plan_limit(json: &[u8]) -> Option<u64> {
    match marker(json)? {
        (b"planLimit", Some(mib)) => Some(mib << 20),
        _ => None,
    }
}

/// Acts on the marker in `json`, if any, for a check drawn at `side` (module docs); without one,
/// the check goes on.
pub fn run(json: &[u8], side: u32) -> Result<(), JobError> {
    let Some((action, arg)) = marker(json) else {
        return Ok(());
    };
    match (action, arg) {
        (b"crash", _) => std::process::abort(),
        (b"crashAtSide", Some(n)) if u64::from(side) >= n => std::process::abort(),
        (b"hang", _) => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
        (b"burst", _) if cfg!(target_os = "linux") => {
            crate::media::limit_address_space(512 << 20)?;
            let mut held: Vec<Vec<u8>> = Vec::new();
            loop {
                let mut chunk = vec![0u8; 64 << 20];
                chunk[0] = 1;
                held.push(std::hint::black_box(chunk));
            }
        }
        (b"reserve", Some(mib)) => {
            drop(std::hint::black_box(vec![0u8; (mib << 20) as usize]));
            Ok(())
        }
        _ => Ok(()),
    }
}

//! A commit across volumes, or where the volume has no no-replace rename (`super::commit_in`):
//! a private copy beside the destination, renamed into place.

use std::ffi::{CStr, OsStr};
use std::fs::File;
use std::os::fd::{AsRawFd, OwnedFd};

use super::{
    Kind, Landed, Opened, Plan, Reason, cname, copy_exact, facts, facts_of, fchmod, openat,
    record_temp, rename_fail, rename_no_replace, renameat, stat_nofollow, sync_dir, temp_name,
    unlinkat,
};
use crate::checks::Fail;

/// Unlinks the temporary `name` only while it is still the regular file of identity `id` (#942
/// review round 4): another file there (a start-up sweep removed ours, and someone made one at the
/// name) is left.
fn unlink_own(dfd: libc::c_int, name: &CStr, id: (u64, u64)) {
    if stat_nofollow(dfd, name).is_ok_and(|st| {
        let f = facts_of(&st);
        f.kind == Kind::File && f.id == id
    }) {
        unlinkat(dfd, name);
    }
}

/// Across volumes: a private copy (`O_EXCL` beside the destination, 0600), given the plan's mode
/// and renamed into place (over the destination, or never over one); then the source is removed
/// if it is still the checked file (unless `keep_source`). A cancel, a full disk or a refused
/// rename removes the copy. Answers the copy's identity and birth, from its own descriptor.
pub(super) fn copy_across(
    src: &Opened,
    dir: &OwnedFd,
    name: &CStr,
    os_name: &OsStr,
    plan: &Plan,
) -> Result<Landed, Fail> {
    plan.check_cancel()?;
    let tmp = cname(&temp_name(os_name, plan.temp_nonce))?;
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let fd = openat(dir.as_raw_fd(), &tmp, flags, 0o600).map_err(Fail::io)?;
    let mut out = File::from(fd);
    let dfd = dir.as_raw_fd();
    // Its identity recorded before anything is written (`TempName::record`); a temporary whose
    // identity cannot be read is left, never removed by its name alone.
    let temp_id = facts(&out)?.id;
    if let Err(e) = record_temp(plan, temp_id, &out) {
        unlink_own(dfd, &tmp, temp_id);
        return Err(Fail::io(e));
    }
    let mut id = (0, 0);
    let done = copy_exact(&src.file, src.facts.size, &mut out, plan)
        .and_then(|()| plan.mode.map_or(Ok(()), |m| fchmod(&out, m)))
        .and_then(|()| facts(&out).map(|f| id = f.id))
        .and_then(|()| {
            if plan.replace {
                renameat(dfd, &tmp, dfd, name).map_err(rename_fail)
            } else {
                rename_no_replace(dfd, &tmp, dfd, name)
            }
        });
    if let Err(f) = done {
        // Test hooks: a cancelled copy stopped as a killed process stops, its temporary left.
        if !(f.reason == Reason::Cancelled && crate::hooks::abandons_cancelled()) {
            unlink_own(dfd, &tmp, temp_id);
        }
        return Err(f);
    }
    sync_dir(dir);
    // The name must now hold the copy written: a temporary swapped before its rename is refused.
    if !stat_nofollow(dfd, name).is_ok_and(|st| facts_of(&st).id == id) {
        return Err(Fail::new(
            Reason::Changed,
            "the copy was swapped before it was moved",
        ));
    }
    let pfd = src.anchor.parent.as_raw_fd();
    let ours =
        stat_nofollow(pfd, &src.anchor.name).is_ok_and(|st| facts_of(&st).id == src.facts.id);
    if ours && !plan.keep_source {
        unlinkat(pfd, &src.anchor.name);
    }
    // Its birth from the same descriptor, after the rename (#942 review round 5).
    Ok(Landed::of(id, &out))
}

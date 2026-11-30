//! Whether a handle's final path is the requested one (#870). Windows compares names without
//! case, so a path spelled otherwise than on disk still opens its file, and its normalised
//! final path is spelled as on disk. In a case-sensitive folder (NTFS allows them) `A` and `a`
//! are siblings, so a junction `A` to `a` gives the same final path but for case: matching
//! without case cannot tell the two apart, and the name the file was opened by does not either
//! (`FILE_NAME_OPENED` is the on-disk spelling too, measured on Windows 11).
//!
//! So the final path must be the requested one exactly, but for the volume part: a drive letter
//! (an object-manager name, compared without case) or a UNC server and share (both names
//! without case), none of which is a directory entry a case-sensitive folder can hold twice.
//! The host spells every path it hands a worker as the file system does.

/// How a handle's final path stands to the requested one.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// The same, but for the case of the volume part (`\\?\C:`, `\\?\UNC\server\share`).
    Same,
    /// The same without case only.
    CaseOnly,
    /// Elsewhere.
    Other,
}

fn fold(w: &[u16]) -> String {
    String::from_utf16_lossy(w).to_lowercase()
}

/// The length of `p`'s volume part: `\\?\C:` or `\\?\UNC\server\share`.
fn volume_len(p: &[u16]) -> usize {
    let unc = p
        .get(4..8)
        .is_some_and(|s| String::from_utf16_lossy(s).eq_ignore_ascii_case("UNC\\"));
    let nth = if unc { 5 } else { 3 };
    p.iter()
        .enumerate()
        .filter(|(_, c)| **c == u16::from(b'\\'))
        .nth(nth)
        .map_or(p.len(), |(i, _)| i)
}

/// Where `got` (a handle's final path) is against `want` (the requested path), both verbatim.
pub(super) fn compare(want: &[u16], got: &[u16]) -> Place {
    let (i, j) = (volume_len(want), volume_len(got));
    if want[i..] == got[j..] && fold(&want[..i]) == fold(&got[..j]) {
        Place::Same
    } else if fold(want) == fold(got) {
        Place::CaseOnly
    } else {
        Place::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn only_the_volume_part_is_compared_without_case() {
        let want = w(r"\\?\c:\Data\jobs\f");
        assert_eq!(compare(&want, &w(r"\\?\C:\Data\jobs\f")), Place::Same);
        assert_eq!(compare(&want, &w(r"\\?\C:\data\jobs\f")), Place::CaseOnly);
        assert_eq!(compare(&want, &w(r"\\?\C:\Data\jobs\F")), Place::CaseOnly);
        assert_eq!(compare(&want, &w(r"\\?\C:\Data\other\f")), Place::Other);
        let unc = w(r"\\?\UNC\Srv\Share\a\f");
        assert_eq!(compare(&unc, &w(r"\\?\unc\srv\share\a\f")), Place::Same);
        assert_eq!(compare(&unc, &w(r"\\?\UNC\Srv\Share\A\f")), Place::CaseOnly);
        assert_eq!(compare(&w(r"\\?\C:"), &w(r"\\?\c:")), Place::Same);
    }
}

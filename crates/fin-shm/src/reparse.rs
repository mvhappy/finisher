//! What a confined walk makes of a Windows reparse point on its way (#1057), pure so every OS
//! tests it. As the library indexer rules (plan 5D Decision 8): only a **name-surrogate** tag
//! (the `0x2000_0000` bit, `IsReparseTagNameSurrogate`: junctions, mount points, symlinks, WSL
//! symlinks and any future tag with the bit) is a link, refused and never followed. A folder
//! with any other tag is data-bearing (OneDrive's Files On-Demand `CLOUD*` folders, including
//! Known Folder Move's Desktop and Documents; Data Deduplication; WOF) and an ordinary folder.
//! A file with a reparse point is never taken for a plain file by a confined operation.

use crate::checks::Kind;

/// `FILE_ATTRIBUTE_DIRECTORY`.
const DIRECTORY: u32 = 0x10;
/// `FILE_ATTRIBUTE_REPARSE_POINT`.
const REPARSE_POINT: u32 = 0x400;
/// The name-surrogate bit of a reparse tag.
const NAME_SURROGATE_BIT: u32 = 0x2000_0000;

/// `IsReparseTagNameSurrogate`: the tag names another file (a link), never data.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn is_name_surrogate(tag: u32) -> bool {
    tag & NAME_SURROGATE_BIT != 0
}

/// The kind a confined walk gives an entry from its `FileAttributeTagInfo` (`attributes`, and
/// `tag`, 0 without a reparse point): a name-surrogate reparse point is a link; a folder with
/// another tag, or none, is a folder; any other reparse point is a link (never followed, never a
/// file); anything else a file.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn walk_kind(attributes: u32, tag: u32) -> Kind {
    let reparse = attributes & REPARSE_POINT != 0;
    let dir = attributes & DIRECTORY != 0;
    match (reparse, dir) {
        (true, _) if is_name_surrogate(tag) => Kind::Link,
        (_, true) => Kind::Dir,
        (true, false) => Kind::Link,
        (false, false) => Kind::File,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNT_POINT: u32 = 0xA000_0003;
    const SYMLINK: u32 = 0xA000_000C;
    const LX_SYMLINK: u32 = 0xA000_001D;
    const CLOUD: u32 = 0x9000_001A;
    const DEDUP: u32 = 0x8000_0013;
    const WOF: u32 = 0x8000_0017;
    const APPEXECLINK: u32 = 0x8000_001B;
    const AF_UNIX: u32 = 0x8000_0023;
    const DIR_RP: u32 = DIRECTORY | REPARSE_POINT;

    #[test]
    fn name_surrogate_folders_are_links() {
        for tag in [MOUNT_POINT, SYMLINK, LX_SYMLINK, 0x2000_0000] {
            assert_eq!(walk_kind(DIR_RP, tag), Kind::Link, "{tag:#x}");
        }
    }

    /// OneDrive Files On-Demand folders (`CLOUD` and `CLOUD_1` … `CLOUD_F`), deduplicated and
    /// WOF folders are ordinary folders on the way to an export.
    #[test]
    fn data_bearing_folders_are_folders() {
        let clouds = (0..=0xF).map(|n| CLOUD | (n << 12));
        for tag in clouds.chain([DEDUP, WOF]) {
            assert_eq!(walk_kind(DIR_RP, tag), Kind::Dir, "{tag:#x}");
        }
    }

    #[test]
    fn reparse_files_are_never_plain_files() {
        for tag in [APPEXECLINK, AF_UNIX, CLOUD, SYMLINK, MOUNT_POINT] {
            assert_eq!(walk_kind(REPARSE_POINT, tag), Kind::Link, "{tag:#x}");
        }
    }

    #[test]
    fn plain_entries_keep_their_kind() {
        assert_eq!(walk_kind(DIRECTORY, 0), Kind::Dir);
        assert_eq!(walk_kind(0x80, 0), Kind::File);
        assert_eq!(walk_kind(0, 0), Kind::File);
    }
}

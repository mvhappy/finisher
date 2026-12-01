//! `fonts.rs`: the font cache opens regular files only, and the kept bytes are given only while
//! their file is the one read, unchanged (#584: ctime, the handle's stamp, eviction to fit).
// Tests build fixtures by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

#[cfg(unix)]
use std::io::{Seek, Write};
use std::path::Path;

use fin_media::jobs::{Bound, BoundFile, FontFileRef, InputBinding, InputName};

use super::*;

#[test]
fn the_font_cache_opens_regular_files_only() {
    let d = tempfile::tempdir().unwrap();
    let cache = d.path().join("fonts");
    std::fs::create_dir_all(&cache).unwrap();
    let font = b"a font's bytes".to_vec();
    let sha = sha256_hex(&font);
    // A regular file whose bytes hash to its name is read.
    std::fs::write(cache.join(&sha), &font).unwrap();
    let dir = DirInput::at(cache.clone());
    assert_eq!(from_cache(&dir, &sha).unwrap().0.as_ref(), &font[..]);
    // A link there is not followed, even to the right bytes.
    std::fs::remove_file(cache.join(&sha)).unwrap();
    let elsewhere = d.path().join("elsewhere.ttf");
    std::fs::write(&elsewhere, &font).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&elsewhere, cache.join(&sha)).unwrap();
        assert!(from_cache(&dir, &sha).is_none());
        std::fs::remove_file(cache.join(&sha)).unwrap();
    }
    // Other bytes, a bad name or a missing file: nothing.
    std::fs::write(cache.join(&sha), b"other bytes").unwrap();
    assert!(from_cache(&dir, &sha).is_none());
    assert!(from_cache(&dir, "../elsewhere.ttf").is_none());
    assert!(from_cache(&dir, &sha256_hex(b"absent")).is_none());
}

/// A face's bytes are read once and given again while their file stamps the same; a file
/// removed, replaced by other bytes or by a link is read again (and so given no more), and
/// a job's new sources start from nothing kept.
#[test]
fn bytes_are_kept_while_their_file_is_unchanged() {
    let d = tempfile::tempdir().unwrap();
    let cache = d.path().join("fonts");
    std::fs::create_dir_all(&cache).unwrap();
    let font = b"a font's bytes".to_vec();
    let sha = sha256_hex(&font);
    std::fs::write(cache.join(&sha), &font).unwrap();
    let fonts = Fonts::new();
    set(&fonts, Some(&cache), &[]);
    let get = || fonts.bytes().get(&sha).map(|b| b.to_vec());
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(fonts.files_read(), 1);
    // Replaced (another file there): read again. The old file stays linked under another name
    // until the replacement is in place, so its inode cannot be handed to the replacement: a
    // freed inode reused within one clock tick would carry the same size, mtime and ctime, and
    // the stamp would rightly call it unchanged.
    let old = d.path().join("old");
    std::fs::hard_link(cache.join(&sha), &old).unwrap();
    std::fs::remove_file(cache.join(&sha)).unwrap();
    std::fs::write(d.path().join("new"), &font).unwrap();
    std::fs::rename(d.path().join("new"), cache.join(&sha)).unwrap();
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(fonts.files_read(), 2);
    std::fs::remove_file(&old).unwrap();
    // Other bytes, then a link to the right ones, then nothing: never the kept bytes.
    std::fs::write(cache.join(&sha), b"other bytes, longer").unwrap();
    assert_eq!(get(), None);
    #[cfg(unix)]
    {
        std::fs::remove_file(cache.join(&sha)).unwrap();
        std::fs::write(d.path().join("elsewhere"), &font).unwrap();
        assert_eq!(get(), None);
        std::os::unix::fs::symlink(d.path().join("elsewhere"), cache.join(&sha)).unwrap();
        assert_eq!(get(), None);
    }
    std::fs::remove_file(cache.join(&sha)).unwrap();
    assert_eq!(get(), None);
    // A new job's sources: read again.
    std::fs::write(cache.join(&sha), &font).unwrap();
    assert_eq!(get(), Some(font.clone()));
    let read = fonts.files_read();
    set(&fonts, Some(&cache), &[]);
    assert_eq!(get(), Some(font));
    assert_eq!(fonts.files_read(), read + 1);
}

/// Rewrites `path` in place (same file, same size) with `bytes`, then puts its modification time
/// back (`cp -p`, `touch -r`, or a timestamp coarser than the rewrite): only its ctime moves.
#[cfg(unix)]
fn rewrite_keeping_mtime(path: &Path, bytes: &[u8]) {
    let before = std::fs::metadata(path).unwrap();
    assert_eq!(before.len(), bytes.len() as u64);
    // Past the clock's tick: the rewrite's ctime is another.
    std::thread::sleep(std::time::Duration::from_millis(30));
    let mut f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.rewind().unwrap();
    f.write_all(bytes).unwrap();
    f.set_modified(before.modified().unwrap()).unwrap();
    drop(f);
    let after = std::fs::metadata(path).unwrap();
    assert_eq!(after.modified().unwrap(), before.modified().unwrap());
}

/// The recorded facts of `path`, as the binding gives a font asset's file.
fn original(path: &Path) -> BoundFile {
    let m = std::fs::metadata(path).unwrap();
    BoundFile {
        path: path.to_str().unwrap().into(),
        size: m.len(),
        mtime_ns: mtime_ns(&m).to_string(),
        file_id: None,
    }
}

/// Sets `fonts`' job sources: the font cache at `cache`, then the font asset files `files`
/// (`(asset, sha256, path)`, in order), bound as the host binds them.
fn set(fonts: &Fonts, cache: Option<&Path>, files: &[(&str, &str, &Path)]) {
    let mut b = InputBinding::new();
    let mut m = ManifestFonts::default();
    if let Some(c) = cache {
        m.cache_input = Some(InputName::fonts());
        b.inputs.insert(
            InputName::fonts(),
            Bound::PresentDir {
                dir: c.to_str().unwrap().into(),
            },
        );
    }
    for (asset, sha, path) in files {
        let input = InputName::font(asset).unwrap();
        b.inputs
            .insert(input.clone(), Bound::Present(original(path)));
        m.files.push(FontFileRef {
            sha256: sha.to_string(),
            input,
        });
    }
    fonts.set(&m, &Inputs::of(b));
}

/// Several font assets may pin one face: each is tried in order, so a first whose bytes are not
/// the face (#327 finding 5) leaves the second to give them.
#[test]
fn the_second_font_candidate_is_used_when_the_first_is_not_its_sha() {
    let d = tempfile::tempdir().unwrap();
    let font = b"the face's bytes".to_vec();
    let sha = sha256_hex(&font);
    let wrong = d.path().join("wrong.ttf");
    std::fs::write(&wrong, b"another face").unwrap();
    let right = d.path().join("right.ttf");
    std::fs::write(&right, &font).unwrap();
    let fonts = Fonts::new();
    set(&fonts, None, &[("f1", &sha, &wrong), ("f2", &sha, &right)]);
    assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
    // A candidate the binding left absent is skipped, not a fault.
    let mut b = InputBinding::new();
    b.inputs.insert(
        InputName::font("f1").unwrap(),
        Bound::absent(Some("changed")),
    );
    b.inputs.insert(
        InputName::font("f2").unwrap(),
        Bound::Present(original(&right)),
    );
    let m = ManifestFonts {
        cache_input: None,
        files: ["f1", "f2"]
            .map(|a| FontFileRef {
                sha256: sha.clone(),
                input: InputName::font(a).unwrap(),
            })
            .to_vec(),
    };
    let fonts = Fonts::new();
    fonts.set(&m, &Inputs::of(b));
    assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
}

/// A font file rewritten in place with other bytes of its size, its mtime put back, is read again
/// (its ctime moved: #584), never given from memory.
#[cfg(unix)]
#[test]
fn a_rewrite_keeping_size_and_mtime_is_read_again() {
    let d = tempfile::tempdir().unwrap();
    let cache = d.path().join("fonts");
    std::fs::create_dir_all(&cache).unwrap();
    let font = b"a font's bytes".to_vec();
    let sha = sha256_hex(&font);
    std::fs::write(cache.join(&sha), &font).unwrap();
    let fonts = Fonts::new();
    set(&fonts, Some(&cache), &[]);
    assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
    rewrite_keeping_mtime(&cache.join(&sha), b"other  bytes!!");
    assert_eq!(fonts.bytes().get(&sha), None);
    assert_eq!(fonts.files_read(), 2);
}

/// A manifest's font asset file (no font cache) is kept as a cache file is: read once, given
/// again while it is unchanged, read again once rewritten in place (its mtime kept) or replaced.
#[test]
fn an_asset_files_bytes_are_kept_while_it_is_unchanged() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("face.ttf");
    let font = b"an asset's font bytes".to_vec();
    let sha = sha256_hex(&font);
    std::fs::write(&path, &font).unwrap();
    let fonts = Fonts::new();
    set(&fonts, None, &[("f1", &sha, &path)]);
    let get = || fonts.bytes().get(&sha).map(|b| b.to_vec());
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(fonts.files_read(), 1);
    // Replaced by another file of the same bytes (and the manifest's facts of it): read again.
    std::fs::write(d.path().join("new"), &font).unwrap();
    std::fs::rename(d.path().join("new"), &path).unwrap();
    set(&fonts, None, &[("f1", &sha, &path)]);
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(fonts.files_read(), 2);
    #[cfg(unix)]
    {
        rewrite_keeping_mtime(&path, b"other bytes, its size");
        assert_eq!(get(), None);
        assert_eq!(fonts.files_read(), 3);
    }
}

/// Past the cap, the least recently given faces are let go, one by one, until the new one fits
/// (#584: everything was cleared, so more faces in use than the cap were all read every frame).
#[test]
fn past_the_cap_the_least_recently_given_go_first() {
    let d = tempfile::tempdir().unwrap();
    let cache = d.path().join("fonts");
    std::fs::create_dir_all(&cache).unwrap();
    let faces: Vec<(Vec<u8>, String)> = ["face a....", "face b....", "face c...."]
        .iter()
        .map(|b| (b.as_bytes().to_vec(), sha256_hex(b.as_bytes())))
        .collect();
    for (bytes, sha) in &faces {
        std::fs::write(cache.join(sha), bytes).unwrap();
    }
    let fonts = Fonts::new();
    set(&fonts, Some(&cache), &[]);
    // Room for two faces of ten bytes.
    lock(&fonts.provider.memo).cap = 25;
    let get = |i: usize| fonts.bytes().get(&faces[i].1).map(|b| b.to_vec());
    let read = |i: usize| {
        let before = fonts.files_read();
        assert_eq!(get(i), Some(faces[i].0.clone()));
        fonts.files_read() - before
    };
    assert_eq!((read(0), read(1), read(0)), (1, 1, 0));
    // `c` lets `b` go (given before `a` was last), not everything.
    assert_eq!(read(2), 1);
    assert_eq!((read(0), read(2)), (0, 0), "the most recent stay");
    assert_eq!(read(1), 1);
    assert_eq!(lock(&fonts.provider.memo).held, 20);
    // A face larger than the cap is given but never kept.
    lock(&fonts.provider.memo).cap = 5;
    assert_eq!((read(0), read(0)), (1, 1));
}

/// Bytes read from a job's sources are not kept once the next job's replaced them (#584: `set`
/// cleared the kept bytes and swapped the sources under two locks, so a read between them could
/// keep the last job's bytes for the next).
#[test]
fn bytes_read_from_replaced_sources_are_not_kept() {
    let d = tempfile::tempdir().unwrap();
    let cache = d.path().join("fonts");
    std::fs::create_dir_all(&cache).unwrap();
    let font = b"a font's bytes".to_vec();
    let sha = sha256_hex(&font);
    std::fs::write(cache.join(&sha), &font).unwrap();
    let fonts = Fonts::new();
    set(&fonts, Some(&cache), &[]);
    let p = &fonts.provider;
    let Err((job, from)) = p.kept_or_job(&sha) else {
        panic!("nothing is kept yet");
    };
    let read = p.fetch(job, &from, &sha).unwrap();
    set(&fonts, Some(&cache), &[]);
    p.keep(&sha, &read);
    assert!(lock(&p.memo).kept.is_empty());
    // Of the current sources, kept.
    assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
    assert_eq!(lock(&p.memo).kept.len(), 1);
}

/// A replayed font cache changed after the bind (#675): the directory, or one above it, swapped
/// for a link to the same bytes is refused, never followed, though the bind saw no link.
#[cfg(unix)]
#[test]
fn a_replayed_font_cache_swapped_for_a_link_is_not_followed() {
    use std::os::unix::fs::symlink;
    let font = b"a font's bytes".to_vec();
    let sha = sha256_hex(&font);
    for swapped in ["inputs/fonts", "inputs"] {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        std::fs::create_dir_all(root.join("inputs/fonts")).unwrap();
        std::fs::write(root.join("inputs/fonts").join(&sha), &font).unwrap();
        let inputs = Inputs::replayed(&[InputName::fonts()], &root);
        let m = ManifestFonts {
            cache_input: Some(InputName::fonts()),
            ..ManifestFonts::default()
        };
        let fonts = Fonts::new();
        fonts.set(&m, &inputs);
        assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
        // The same tree moved away and linked back in its place.
        let moved = root.join("moved");
        std::fs::rename(root.join(swapped), &moved).unwrap();
        symlink(&moved, root.join(swapped)).unwrap();
        fonts.set(&m, &inputs);
        assert_eq!(fonts.bytes().get(&sha), None, "{swapped}");
    }
}

/// Kept bytes of a replayed font cache (#722): once the directory, or one above it, is swapped
/// for a link to the same tree, the next get re-stamps through the no-follow open, finds no
/// file and gives nothing, though the bytes were kept and the job's sources were not replaced.
#[cfg(unix)]
#[test]
fn kept_bytes_of_a_replayed_cache_swapped_for_a_link_are_not_given_again() {
    use std::os::unix::fs::symlink;
    let font = b"a font's bytes".to_vec();
    let sha = sha256_hex(&font);
    for swapped in ["inputs/fonts", "inputs"] {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        std::fs::create_dir_all(root.join("inputs/fonts")).unwrap();
        std::fs::write(root.join("inputs/fonts").join(&sha), &font).unwrap();
        let inputs = Inputs::replayed(&[InputName::fonts()], &root);
        let m = ManifestFonts {
            cache_input: Some(InputName::fonts()),
            ..ManifestFonts::default()
        };
        let fonts = Fonts::new();
        fonts.set(&m, &inputs);
        assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
        assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
        assert_eq!(fonts.files_read(), 1, "kept while unchanged");
        let moved = root.join("moved");
        std::fs::rename(root.join(swapped), &moved).unwrap();
        symlink(&moved, root.join(swapped)).unwrap();
        assert_eq!(fonts.bytes().get(&sha), None, "{swapped}");
    }
}

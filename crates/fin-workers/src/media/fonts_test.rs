//! `fonts.rs`: the font cache opens regular files only, and the kept bytes are given only while
//! their file is the one read, unchanged (#584: ctime, the handle's stamp, eviction to fit).
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

#[cfg(unix)]
use std::io::{Seek, Write};

use fin_media::jobs::FontFileRef;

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
    assert_eq!(from_cache(&cache, &sha).unwrap().0.as_ref(), &font[..]);
    // A link there is not followed, even to the right bytes.
    std::fs::remove_file(cache.join(&sha)).unwrap();
    let elsewhere = d.path().join("elsewhere.ttf");
    std::fs::write(&elsewhere, &font).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&elsewhere, cache.join(&sha)).unwrap();
        assert!(from_cache(&cache, &sha).is_none());
        std::fs::remove_file(cache.join(&sha)).unwrap();
    }
    // Other bytes, a bad name or a missing file: nothing.
    std::fs::write(cache.join(&sha), b"other bytes").unwrap();
    assert!(from_cache(&cache, &sha).is_none());
    assert!(from_cache(&cache, "../elsewhere.ttf").is_none());
    assert!(from_cache(&cache, &sha256_hex(b"absent")).is_none());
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
    let sources = ManifestFonts {
        cache: Some(cache.to_str().unwrap().into()),
        files: Vec::new(),
    };
    fonts.set(&sources);
    let get = || fonts.bytes().get(&sha).map(|b| b.to_vec());
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(fonts.files_read(), 1);
    // Replaced (another file there): read again.
    std::fs::remove_file(cache.join(&sha)).unwrap();
    std::fs::write(d.path().join("new"), &font).unwrap();
    std::fs::rename(d.path().join("new"), cache.join(&sha)).unwrap();
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(fonts.files_read(), 2);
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
    fonts.set(&sources);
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

/// The recorded facts of `path`, as the manifest gives a font asset's file.
fn original(path: &Path) -> OriginalFile {
    let m = std::fs::metadata(path).unwrap();
    OriginalFile {
        path: path.to_str().unwrap().into(),
        size: m.len(),
        mtime_ns: mtime_ns(&m).to_string(),
        file_id: None,
    }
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
    fonts.set(&ManifestFonts {
        cache: Some(cache.to_str().unwrap().into()),
        files: Vec::new(),
    });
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
    let sources = |path: &Path| ManifestFonts {
        cache: None,
        files: vec![FontFileRef {
            sha256: sha.clone(),
            original: original(path),
        }],
    };
    fonts.set(&sources(&path));
    let get = || fonts.bytes().get(&sha).map(|b| b.to_vec());
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(get(), Some(font.clone()));
    assert_eq!(fonts.files_read(), 1);
    // Replaced by another file of the same bytes (and the manifest's facts of it): read again.
    std::fs::write(d.path().join("new"), &font).unwrap();
    std::fs::rename(d.path().join("new"), &path).unwrap();
    fonts.set(&sources(&path));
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
    fonts.set(&ManifestFonts {
        cache: Some(cache.to_str().unwrap().into()),
        files: Vec::new(),
    });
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
    let sources = ManifestFonts {
        cache: Some(cache.to_str().unwrap().into()),
        files: Vec::new(),
    };
    fonts.set(&sources);
    let p = &fonts.provider;
    let Err((job, from)) = p.kept_or_job(&sha) else {
        panic!("nothing is kept yet");
    };
    let read = p.fetch(job, &from, &sha).unwrap();
    fonts.set(&sources);
    p.keep(&sha, &read);
    assert!(lock(&p.memo).kept.is_empty());
    // Of the current sources, kept.
    assert_eq!(fonts.bytes().get(&sha).as_deref(), Some(&font[..]));
    assert_eq!(lock(&p.memo).kept.len(), 1);
}

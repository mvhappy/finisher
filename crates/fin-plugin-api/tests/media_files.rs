//! Reading a media pack's files at validation (plan 8H Tasks 2 and 3):
//! a file that exists but cannot be read is refused, static textures are counted before any is
//! read, every texture is a whole, well-formed PNG, and a legacy manifest's features are judged
//! against the host the caller validates for.

use std::cell::RefCell;

use fin_plugin_api::{Invalid, Manifest, PackageFiles, StructuralChecks, validate};
use serde_json::{Value, json};

use crate::media_manifest::{errors, files, media_ctx, pack};
use crate::support::{MemFiles, set};

/// The PNG chunks' CRC-32 (ISO 3309, as PNG's §5.3 defines it).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in bytes {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// A real PNG of `w`×`h`, `depth` bits, colour type `colour`, every sample 0.
pub fn real_png(w: u32, h: u32, depth: png::BitDepth, colour: png::ColorType) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_depth(depth);
    e.set_color(colour);
    let mut wr = e.write_header().unwrap();
    let bits = match depth {
        png::BitDepth::One => 1,
        png::BitDepth::Two => 2,
        png::BitDepth::Four => 4,
        png::BitDepth::Eight => 8,
        png::BitDepth::Sixteen => 16,
    };
    let row = (w as usize * colour.samples() * bits).div_ceil(8);
    wr.write_image_data(&vec![0; row * h as usize]).unwrap();
    wr.finish().unwrap();
    out
}

/// An 8-bit RGBA PNG of `w`×`h`.
pub fn rgba8(w: u32, h: u32) -> Vec<u8> {
    real_png(w, h, png::BitDepth::Eight, png::ColorType::Rgba)
}

/// The chunks of `png`: `(type, data)`, in order.
pub fn chunks(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let mut at = 8;
    let mut v = Vec::new();
    while at + 12 <= png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let ty: [u8; 4] = png[at + 4..at + 8].try_into().unwrap();
        v.push((ty, png[at + 8..at + 8 + len].to_vec()));
        at += 12 + len;
    }
    v
}

/// A PNG of `chunks`, each with its correct CRC.
pub fn assemble(chunks: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    for (ty, data) in chunks {
        b.extend((data.len() as u32).to_be_bytes());
        let mut crc = ty.to_vec();
        crc.extend(data);
        b.extend(ty);
        b.extend(data);
        b.extend(crc32(&crc).to_be_bytes());
    }
    b
}

/// A real 1×1 PNG whose IHDR then says `w`×`h` at `depth` bits (CRCs correct; its pixels do not
/// match, so only a reader that stops at the header accepts its size).
pub fn header_only(w: u32, h: u32, depth: u8) -> Vec<u8> {
    let mut c = chunks(&real_png(
        1,
        1,
        png::BitDepth::Sixteen,
        png::ColorType::Rgba,
    ));
    c[0].1[0..4].copy_from_slice(&w.to_be_bytes());
    c[0].1[4..8].copy_from_slice(&h.to_be_bytes());
    c[0].1[8] = depth;
    assemble(&c)
}

/// Package files that log every read and cannot read the paths in `unreadable` (which exist).
struct Logged {
    inner: MemFiles,
    unreadable: Vec<String>,
    reads: RefCell<Vec<String>>,
}

impl Logged {
    fn new(inner: MemFiles, unreadable: &[&str]) -> Self {
        Logged {
            inner,
            unreadable: unreadable.iter().map(|s| s.to_string()).collect(),
            reads: RefCell::default(),
        }
    }
}

impl PackageFiles for Logged {
    fn exists(&self, path: &str) -> bool {
        self.inner.exists(path) || self.unreadable.iter().any(|p| p == path)
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.reads.borrow_mut().push(path.to_string());
        if self.unreadable.iter().any(|p| p == path) {
            None
        } else {
            self.inner.read(path)
        }
    }
}

fn check(v: &Value, f: &dyn PackageFiles) -> Result<Manifest, Vec<Invalid>> {
    validate(
        &serde_json::to_vec(v).unwrap(),
        f,
        &media_ctx(&StructuralChecks),
    )
}

fn with_texture(v: Value, n: usize) -> (Value, MemFiles) {
    let mut f = files();
    let mut list = Vec::new();
    for i in 0..n {
        let file = format!("textures/{i}.png");
        f = f.with(&file, &rgba8(4, 4));
        list.push(json!({ "name": format!("t{i}"), "file": file }));
    }
    (set(v, "/contributes/effects/0/textures", json!(list)), f)
}

#[test]
fn unreadable_media_files_refused() {
    let (v, f) = with_texture(pack(), 1);
    assert_eq!(errors(check(&v, &Logged::new(f.clone(), &[]))), []);
    for (path, pointer) in [
        ("shaders/glow.wgsl", "/contributes/effects/0/wgsl"),
        ("textures/0.png", "/contributes/effects/0/textures/0/file"),
        ("luts/warm.cube", "/contributes/luts/0/file"),
    ] {
        let files = Logged::new(f.clone().without(path), &[path]);
        let errs = check(&v, &files).unwrap_err();
        assert_eq!(
            errs.iter()
                .map(|e| (e.path().unwrap_or_default(), e.reason().unwrap_or_default()))
                .collect::<Vec<_>>(),
            [(pointer, "fileUnreadable")],
            "{path}"
        );
        assert_eq!(errs[0].details["file"], path);
    }
}

#[test]
fn texture_count_checked_before_reading() {
    let (v, f) = with_texture(pack(), 5);
    let files = Logged::new(f, &[]);
    assert_eq!(
        errors(check(&v, &files)),
        [(
            "/contributes/effects/0/textures".into(),
            "stageTextures".into()
        )]
    );
    let read: Vec<String> = files
        .reads
        .borrow()
        .iter()
        .filter(|p| p.starts_with("textures/"))
        .cloned()
        .collect();
    assert_eq!(read, Vec::<String>::new());
}

#[test]
fn legacy_manifest_judged_against_announced_features() {
    // No `requires`: a 1.x manifest using kinds a host announces after the freeze must list them.
    let mut v = pack();
    v.as_object_mut().unwrap().remove("requires");
    let errs = check(&v, &files()).unwrap_err();
    assert_eq!(
        errs.iter()
            .map(|e| (e.path().unwrap_or_default(), e.reason().unwrap_or_default()))
            .collect::<Vec<_>>(),
        [("/requires", "featureUndeclared")]
    );
    let listed = errs[0].details["features"].as_array().unwrap();
    for kind in [
        "kind:effects",
        "kind:generators",
        "kind:luts",
        "kind:transitions",
    ] {
        assert!(listed.contains(&json!(kind)), "{kind}: {listed:?}");
    }
    // Listing them is enough.
    assert_eq!(errors(check(&pack(), &files())), []);
}

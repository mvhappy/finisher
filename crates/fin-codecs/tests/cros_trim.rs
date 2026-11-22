//! The trimmed `cros-codecs` copy (6B-2 Task 2, OD1/OD10): the VP9 and AV1 parsers resolve
//! through the `[patch.crates-io]` copy under `third_party/cros-codecs/` and parse real
//! streams, and the copy's source holds no H.264, HEVC or VP8 module.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use cros_codecs::codec::av1::parser::{ObuAction, ObuType, ParsedObu, Parser as Av1Parser};
use cros_codecs::codec::vp9::parser::{FrameType, Parser as Vp9Parser, Profile};
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_container::{Demuxer, Limits};

fn first_sample(file: Vec<u8>) -> Vec<u8> {
    let mut demux = Demuxer::open(Cursor::new(file), &Limits::default()).unwrap();
    let track = demux.video().unwrap().track;
    let mut buf = Vec::new();
    demux.read_sample(track, 0, &mut buf).unwrap();
    buf
}

#[test]
fn vp9_and_av1_parsers_reachable() {
    // VP9: libvpx's 8x8 vector, first frame, through the trimmed parser.
    let vector =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/vp9/vp90-2-02-size-08x08.webm");
    let packet = first_sample(fs::read(vector).unwrap());
    let frames = Vp9Parser::default().parse_chunk(&packet).unwrap();
    let header = &frames[0].header;
    assert_eq!(header.frame_type, FrameType::KeyFrame);
    assert_eq!(header.profile, Profile::Profile0);
    assert_eq!((header.width, header.height), (8, 8));

    // AV1: an SVT-AV1 clip's first temporal unit; its sequence header carries the size.
    let clip = pattern_clip(&ClipSpec {
        frames: 2,
        ..Default::default()
    })
    .unwrap();
    let tu = first_sample(clip);
    let (mut parser, mut at, mut seq) = (Av1Parser::default(), 0, None);
    while at < tu.len() {
        match parser.read_obu(&tu[at..]).unwrap() {
            ObuAction::Drop(n) => at += n as usize,
            ObuAction::Process(obu) => {
                at += obu.bytes_used;
                let is_seq = obu.header.obu_type == ObuType::SequenceHeader;
                let parsed = parser.parse_obu(obu).unwrap();
                if is_seq {
                    let ParsedObu::SequenceHeader(s) = parsed else {
                        panic!("not a sequence header")
                    };
                    seq = Some(s);
                    break;
                }
            }
        }
    }
    let seq = seq.expect("the first temporal unit has a sequence header");
    assert_eq!(
        (
            seq.max_frame_width_minus_1 + 1,
            seq.max_frame_height_minus_1 + 1
        ),
        (320, 180)
    );
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn trimmed_crate_has_no_h26x() {
    let copy = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/cros-codecs");
    let src = copy.join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(
        files.len() >= 8,
        "{} source files: is the copy there?",
        files.len()
    );
    let refused = ["h264", "h265", "hevc", "vp8"];
    for f in &files {
        let rel = f
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        for r in refused {
            assert!(!rel.contains(r), "{rel} is named for {r}");
        }
        for line in fs::read_to_string(f).unwrap().lines() {
            let l = line.trim_start();
            if l.starts_with("//") {
                continue;
            }
            let lower = l.to_lowercase();
            for r in refused {
                assert!(
                    !(lower.contains("mod ") || lower.contains("use ") || lower.contains("#[path"))
                        || !lower.contains(r),
                    "{rel}: {line}"
                );
            }
        }
    }
    // No features and no dev-dependencies; `log` without its release level cap.
    let manifest: String = fs::read_to_string(copy.join("Cargo.toml"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!manifest.contains("[features]"));
    assert!(!manifest.contains("[dev-dependencies"));
    assert!(!manifest.contains("release_max_level"));
}

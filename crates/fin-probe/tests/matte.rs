//! `asset.probe {as: matte}` (plan 6D Task 4, Decision 22): a video file probed as a matte is
//! a `matte` asset with the file's video stream; its audio is ignored, and a file with no video
//! is refused.

use fin_core::AssetKind;
use fin_probe::fixtures::{FixtureOpts, write_fixture_mp4, write_m4a, write_png};
use fin_probe::probe;

#[test]
fn probe_as_matte_keeps_the_video() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alpha.mp4");
    write_fixture_mp4(
        &path,
        FixtureOpts {
            audio: true,
            ..FixtureOpts::default()
        },
    );
    let media = probe(&path).unwrap();
    assert_eq!(media.kind, AssetKind::Media);
    assert!(media.audio.is_some());
    let matte = media.clone().matte(&path).unwrap();
    assert_eq!(matte.kind, AssetKind::Matte);
    assert_eq!(matte.video, media.video);
    assert_eq!(matte.duration, media.duration);
    assert_eq!(matte.audio, None, "a matte's audio is ignored");
    assert_eq!(
        (matte.fingerprint.as_str(), matte.size),
        (media.fingerprint.as_str(), media.size)
    );
}

#[test]
fn probe_as_matte_refuses_a_file_without_video() {
    let dir = tempfile::tempdir().unwrap();
    let m4a = dir.path().join("voice.m4a");
    write_m4a(&m4a, FixtureOpts::default());
    let png = dir.path().join("still.png");
    write_png(&png, 8, 8);
    for path in [m4a, png] {
        let e = probe(&path).unwrap().matte(&path).unwrap_err();
        assert_eq!(e.code, "UNSUPPORTED_CONTAINER", "{e:?}");
        assert_eq!(e.details["reason"], "a matte is a video file", "{e:?}");
        assert!(e.fix.is_some());
    }
}

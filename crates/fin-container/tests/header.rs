//! Codec facts from the headers alone (MEDIAIO-2 part 2): `header_facts` answers what an open's
//! `MediaInfo` says of the container and the first tracks' codecs, for MP4 and WebM, and still
//! answers for a file whose tables are over `max_samples` (it expands none).

mod common;

use std::io::Cursor;

use common::{av1c, cfr, with_audio};
use fin_container::testing::webm_writer::{Block, Options, Track, opus_head, write};
use fin_container::{Demuxer, HeaderFacts, HeaderVideo, Limits, header_facts};
use fin_media::{AudioCodec, ContainerKind, VideoCodec};

fn facts(bytes: &[u8], limits: &Limits) -> HeaderFacts {
    header_facts(Cursor::new(bytes.to_vec()), limits).unwrap()
}

/// The same facts from an open's `MediaInfo`.
fn opened(bytes: &[u8]) -> HeaderFacts {
    let d = Demuxer::open(Cursor::new(bytes.to_vec()), &Limits::default()).unwrap();
    let info = d.info();
    HeaderFacts {
        container: info.container,
        video: info.video.as_ref().map(|v| HeaderVideo {
            codec: v.codec,
            profile: v.profile,
        }),
        audio: info.audio.as_ref().map(|a| a.codec),
    }
}

fn tight(max_samples: u32) -> Limits {
    Limits {
        max_samples,
        ..Limits::default()
    }
}

#[test]
fn mp4_facts_are_the_open_ones() {
    for bytes in [with_audio(30, 312), cfr(30)] {
        let f = facts(&bytes, &Limits::default());
        assert_eq!(f, opened(&bytes));
        assert_eq!(f.container, ContainerKind::Mp4);
        assert_eq!(f.video.map(|v| v.codec), Some(VideoCodec::Av1));
    }
    assert_eq!(
        facts(&with_audio(30, 312), &Limits::default()).audio,
        Some(AudioCodec::Opus)
    );
}

#[test]
fn mp4_tables_over_the_limit_still_give_their_codecs() {
    let bytes = with_audio(30, 312);
    let e = Demuxer::open(Cursor::new(bytes.clone()), &tight(10))
        .err()
        .expect("an open expands the tables");
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(facts(&bytes, &tight(10)), opened(&bytes));
}

fn webm() -> Vec<u8> {
    let video = Track {
        private: Some(av1c()),
        ..Track::video(1, "V_AV1", 320, 180)
    };
    let audio = Track {
        private: Some(opus_head(2, 312)),
        ..Track::audio(2, "A_OPUS", 48_000.0, 2)
    };
    let mut blocks: Vec<Block> = (0..30)
        .map(|i| Block::simple(1, i * 33, i % 10 == 0, vec![i as u8; 24]))
        .collect();
    blocks.extend((0..50).map(|i| Block::simple(2, i * 20, true, vec![0x80; 12])));
    blocks.sort_by_key(|b| (b.ts, b.track));
    write(&Options::default(), &[video, audio], &blocks)
}

#[test]
fn webm_facts_are_the_open_ones_and_need_no_cluster() {
    let bytes = webm();
    let f = facts(&bytes, &Limits::default());
    assert_eq!(f, opened(&bytes));
    assert_eq!(f.container, ContainerKind::Webm);
    assert_eq!(f.audio, Some(AudioCodec::Opus));
    // Its blocks are over the limit: an open refuses, the header read does not scan them.
    let e = Demuxer::open(Cursor::new(bytes.clone()), &tight(5))
        .err()
        .expect("an open scans the clusters");
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(facts(&bytes, &tight(5)), f);
}

#[test]
fn not_a_container_is_refused() {
    let e = header_facts(Cursor::new(b"hello, world".to_vec()), &Limits::default()).unwrap_err();
    assert_eq!(e.code, "UNSUPPORTED_CONTAINER");
}

/// `open_video` reads the video track as `open` does and never the audio (a matte's table).
#[test]
fn open_video_reads_no_audio() {
    for bytes in [with_audio(30, 312), webm()] {
        let all = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
        let video = Demuxer::open_video(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
        assert_eq!(video.video(), all.video());
        assert!(video.audio().is_none() && video.info().audio.is_none());
        assert_eq!(video.info().ignored.len(), all.info().ignored.len() + 1);
        // Its audio's samples are not counted against the limit: 30 video frames pass at 30.
        Demuxer::open_video(Cursor::new(bytes), &tight(30)).unwrap();
    }
}

/// `open_audio` reads the audio track as `open` does and never the video (an audio reader's,
/// #224: a source's video reader holds the video table).
#[test]
fn open_audio_reads_no_video() {
    for bytes in [with_audio(30, 312), webm()] {
        let all = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
        let audio = Demuxer::open_audio(Cursor::new(bytes), &Limits::default()).unwrap();
        assert_eq!(audio.audio(), all.audio());
        assert_eq!(audio.info().audio, all.info().audio);
        assert!(audio.video().is_none() && audio.info().video.is_none());
        assert_eq!(audio.info().ignored.len(), all.info().ignored.len() + 1);
    }
}

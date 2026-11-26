//! Codec facts from the headers alone (MEDIAIO-2 part 2): `header_facts` answers what an open's
//! `MediaInfo` says of the container and the first tracks' codecs, for MP4 and WebM, and still
//! answers for a file whose tables are over `max_samples` (it expands none).

mod common;

use std::io::Cursor;

use common::{av1c, cfr, data, dops, video, with_audio};
use fin_container::mux::knobs::{FileKnobs, TrackKnobs};
use fin_container::testing::webm_writer::{Block, Options, Track, opus_head, write};
use fin_container::{
    AudioTrackConfig, CodecConfig, Demuxer, HeaderFacts, HeaderVideo, Limits, Mp4Options,
    Mp4Writer, header_facts,
};
use fin_media::{AudioCodec, ContainerKind, Rotation, VideoCodec};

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

/// Video plus Opus audio, as [`with_audio`] with 312 samples of priming (an audio edit list),
/// written with `file`'s knobs and, on the video, an empty edit before its media.
fn av(file: FileKnobs, empty_edit: Option<u64>) -> Vec<u8> {
    let opts = Mp4Options {
        knobs: file,
        ..Default::default()
    };
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), opts).unwrap();
    let v = w.add_video(video(Rotation::R0)).unwrap();
    w.set_knobs(
        v,
        TrackKnobs {
            empty_edit,
            ..TrackKnobs::default()
        },
    );
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Opus { dops: dops(312) },
            sample_rate: 48_000,
            channels: 2,
            priming: 312,
            presented: None,
        })
        .unwrap();
    for i in 0..30u32 {
        let t = i as i64 * 1001;
        w.write(v, &data(i), t, t, 1001, i % 30 == 0).unwrap();
        for k in 0..2 {
            let s = (i * 2 + k) as i64 * 800;
            w.write(a, &data(5000 + i * 2 + k), s, s, 800, true)
                .unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

/// `open_audio` reads the audio track as `open` does and never the video (an audio reader's,
/// #224: a source's video reader holds the video table): an MP4 whose audio has an edit list
/// (its priming), one whose video starts after an empty edit, a fragmented one, and a WebM.
#[test]
fn open_audio_reads_no_video() {
    let fragmented = FileKnobs {
        fragment_every: Some(10),
    };
    let cases = [
        (with_audio(30, 312), 60),
        (av(FileKnobs::default(), Some(3000)), 60),
        (av(fragmented, None), 60),
        (webm(), 50),
    ];
    for (i, (bytes, samples)) in cases.into_iter().enumerate() {
        let all = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
        let audio = Demuxer::open_audio(Cursor::new(bytes), &Limits::default()).unwrap();
        assert!(
            all.audio().is_some_and(|a| a.sample_count() == samples),
            "case {i}"
        );
        assert_eq!(audio.audio(), all.audio(), "case {i}");
        assert_eq!(audio.info().audio, all.info().audio, "case {i}");
        assert_eq!(all.info().fragmented, i == 2, "case {i}");
        assert_eq!(audio.info().fragmented, all.info().fragmented, "case {i}");
        assert!(audio.video().is_none() && audio.info().video.is_none());
        assert_eq!(audio.info().ignored.len(), all.info().ignored.len() + 1);
    }
}

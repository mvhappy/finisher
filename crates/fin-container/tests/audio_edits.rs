//! Audio edit lists (readiness audit MEDIAIO-1, MEDIAIO-4): an initial empty edit is the
//! track's presentation start (`AudioTrackInfo.start`, silence the reader pads), every edit with
//! media in it is one run of the track's presentation (`AudioTrack::runs`), and presentation
//! times that overflow are `MEDIA_CORRUPT`, never a panic.

mod common;

use std::io::Cursor;

use common::{data, dops};
use fin_container::mux::knobs::TrackKnobs;
use fin_container::{AudioRun, AudioTrackConfig, CodecConfig, Demuxer, Limits, Mp4Writer};
use fin_core::Rational;

/// An audio-only MP4 (movie timescale 48,000, the rate) of `packets` 960-sample Opus packets
/// with priming 312 and the edit list `edits` (`(movie ticks, media time)`).
fn file(edits: Vec<(u64, Option<u64>)>, packets: u32) -> Vec<u8> {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Opus { dops: dops(312) },
            sample_rate: 48_000,
            channels: 2,
            priming: 312,
            presented: None,
        })
        .unwrap();
    w.set_knobs(
        a,
        TrackKnobs {
            edits: Some(edits),
            ..Default::default()
        },
    );
    for k in 0..packets {
        let s = k as i64 * 960;
        w.write(a, &data(900 + k), s, s, 960, true).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn open(bytes: Vec<u8>) -> Demuxer<Cursor<Vec<u8>>> {
    Demuxer::open(Cursor::new(bytes), &Limits::default()).unwrap()
}

fn run(at: u64, from: u64, to: u64) -> AudioRun {
    AudioRun { at, from, to }
}

/// A 0.5 s empty edit before the media: the audio starts at 0.5 s, as the video beside it would.
#[test]
fn initial_empty_edit_is_the_presentation_start() {
    let d = open(file(vec![(24_000, None), (48_000, Some(312))], 60));
    let a = d.info().audio.clone().unwrap();
    assert_eq!((a.start, a.priming), (24_000, 312));
    assert_eq!(a.padding as u64, 60 * 960 - 312 - 48_000);
    assert_eq!(d.audio().unwrap().runs(), &[run(24_000, 312, 48_312)]);
    assert_eq!(d.info().duration, Rational::new(72_000, 48_000).unwrap());
}

/// Without an empty edit nothing moves: `start` is 0 and is not serialised.
#[test]
fn no_empty_edit_starts_at_zero() {
    let d = open(file(vec![(48_000, Some(312))], 60));
    let a = d.info().audio.clone().unwrap();
    assert_eq!((a.start, a.priming), (0, 312));
    assert_eq!(d.audio().unwrap().runs(), &[run(0, 312, 48_312)]);
    let json = serde_json::to_value(&a).unwrap();
    assert!(json.get("start").is_none(), "{json}");
    let a2: fin_media::AudioTrackInfo = serde_json::from_value(json).unwrap();
    assert_eq!(a2, a);
    // `start` round-trips when set.
    let d = open(file(vec![(24_000, None), (48_000, Some(312))], 60));
    let json = serde_json::to_value(d.info().audio.as_ref().unwrap()).unwrap();
    assert_eq!(json["start"], 24_000);
}

/// Several edits are several runs: a cut in the media, a gap of silence between them, each at
/// its own presentation time (not one run of their summed length).
#[test]
fn multi_edit_lists_are_runs() {
    let d = open(file(
        vec![(1000, Some(312)), (500, None), (2000, Some(5000))],
        60,
    ));
    let a = d.info().audio.clone().unwrap();
    assert_eq!((a.start, a.priming), (0, 312));
    assert_eq!(
        d.audio().unwrap().runs(),
        &[run(0, 312, 1312), run(1500, 5000, 7000)]
    );
    assert_eq!(a.padding as u64, 60 * 960 - 7000);
    assert_eq!(d.info().duration, Rational::new(3500, 48_000).unwrap());
    // An edit that repeats the media is a run too (the reader refuses to present it).
    let d = open(file(vec![(1000, Some(312)), (1000, Some(312))], 60));
    assert_eq!(
        d.audio().unwrap().runs(),
        &[run(0, 312, 1312), run(1000, 312, 1312)]
    );
}

/// Edits whose media lies past the track present nothing; an open last edit runs to the end.
#[test]
fn runs_are_clamped_to_the_media() {
    let d = open(file(vec![(1000, Some(1_000_000)), (0, Some(312))], 10));
    assert_eq!(d.audio().unwrap().runs(), &[run(1000, 312, 9600)]);
    let a = d.info().audio.clone().unwrap();
    assert_eq!((a.start, a.priming, a.padding), (1000, 312, 0));
}

/// MEDIAIO-4: presentation times past `i64` are `MEDIA_CORRUPT` (a panic in debug builds and a
/// wrapped length in release ones before).
#[test]
fn presentation_overflow_is_corrupt() {
    let huge = i64::MAX as u64 - 10;
    let Err(e) = Demuxer::open(
        Cursor::new(file(vec![(huge, None), (1000, Some(312))], 10)),
        &Limits::default(),
    ) else {
        panic!("an overflowing presentation time opened");
    };
    assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
}

/// Review of 0479509c (finding 1): a final empty edit is presented silence, so it counts toward
/// the presentation's end and the track's presented length; an edit list of only an empty edit
/// presents that much silence (and no run).
#[test]
fn trailing_and_empty_only_edits_are_presented() {
    let d = open(file(vec![(48_000, Some(312)), (24_000, None)], 60));
    let t = d.audio().unwrap();
    assert_eq!(t.runs(), &[run(0, 312, 48_312)]);
    assert_eq!(t.presented(), 72_000);
    assert_eq!(d.info().duration, Rational::new(3, 2).unwrap());
    let d = open(file(vec![(24_000, None)], 60));
    let t = d.audio().unwrap();
    assert_eq!(t.runs(), &[]);
    assert_eq!(t.presented(), 24_000);
    assert_eq!(d.info().duration, Rational::new(1, 2).unwrap());
    // Without an edit list, what is presented is everything after the priming.
    let d = open(file(vec![(1000, Some(312))], 10));
    assert_eq!(d.audio().unwrap().presented(), 1000);
}

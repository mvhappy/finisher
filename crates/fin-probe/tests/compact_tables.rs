//! MEDIAIO-2 part 2 (review of #224): an audio track whose `stsz` gives every sample one size is
//! read without expanding its table, so a PCM MOV of any length stays in process. Golden values
//! pin the probe and every audio sample (times, size, offset, bytes) of files under the in-process
//! limit to what the expanded tables gave before the compact form (`FIN_GOLDEN_PRINT=1` prints).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use fin_container::{Demuxer, Limits};
use fin_probe::fixtures::{
    FixtureOpts, write_fixture_mov, write_fixture_mp4, write_m4a, write_pcm_mov,
    write_sample_table_mp4,
};
use fin_probe::{IN_PROCESS_MAX_SAMPLES, in_process_limit, probe};

/// BLAKE3 of the probe's JSON, and of every audio sample's facts and bytes in decode order.
fn digests(path: &Path) -> (String, String) {
    let p = probe(path).unwrap();
    let probe_hash = blake3::hash(&serde_json::to_vec(&p).unwrap())
        .to_hex()
        .to_string();
    let mut d = Demuxer::open(
        BufReader::new(File::open(path).unwrap()),
        &Limits::default(),
    )
    .unwrap();
    let mut h = blake3::Hasher::new();
    let Some(a) = d.audio() else {
        return (probe_hash, "none".into());
    };
    let (track, n) = (a.track, a.sample_count());
    let facts: Vec<_> = (0..n).map(|i| a.sample(i).unwrap()).collect();
    h.update(format!("{n} {:?} {}", a.runs(), a.presented()).as_bytes());
    let mut buf = Vec::new();
    for (i, s) in facts.iter().enumerate() {
        h.update(
            format!(
                "{} {} {} {} {} {};",
                s.dts, s.cts, s.duration, s.size, s.offset, s.keyframe
            )
            .as_bytes(),
        );
        d.read_sample(track, i as u32, &mut buf).unwrap();
        h.update(&buf);
    }
    (probe_hash, h.finalize().to_hex().to_string())
}

type Writer = fn(&Path);

fn files() -> Vec<(&'static str, Writer)> {
    vec![
        ("tables", |p| write_sample_table_mp4(p, 1000)),
        ("mp4", |p| write_fixture_mp4(p, FixtureOpts::default())),
        ("mov", |p| write_fixture_mov(p, FixtureOpts::default())),
        ("m4a", |p| write_m4a(p, FixtureOpts::default())),
        ("pcm-gaps", |p| write_pcm_mov(p, 200_000, 1024, 16)),
        ("pcm-contiguous", |p| write_pcm_mov(p, 1000, 7, 0)),
        ("opus-edited", write_edited_opus),
    ]
}

/// An audio-only MP4 of 500 Opus packets of one size (a uniform `stsz`) with 312 samples of
/// priming and 20,000 presented: an edit list over the uniform table.
fn write_edited_opus(path: &Path) {
    use fin_container::{AudioTrackConfig, CodecConfig, Mp4Options, Mp4Writer};
    // dOps: version, channels, pre-skip, input rate, gain, mapping family.
    let dops = [
        &[0u8, 2][..],
        &312u16.to_be_bytes(),
        &48_000u32.to_be_bytes(),
        &[0, 0, 0],
    ]
    .concat();
    let mut w = Mp4Writer::new(std::io::Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Opus { dops },
            sample_rate: 48_000,
            channels: 2,
            priming: 312,
            presented: Some(20_000),
        })
        .unwrap();
    for i in 0..500i64 {
        w.write(
            a,
            &[0xfc, (i % 251) as u8, 7, 7],
            i * 960,
            i * 960,
            960,
            true,
        )
        .unwrap();
    }
    std::fs::write(path, w.finish().unwrap().into_inner()).unwrap();
}

/// Recorded from the expanded tables (branch head 'dc0cc5e8', before the compact form).
const GOLDEN: &[(&str, &str, &str)] = &[
    (
        "tables",
        "1d9d371a8d11dcf02b1eb1adce63caedf007ba5f5b83ac298d3e666be6f989a5",
        "959debd061e8f7f91f8a5b8a0b18664d5e661a133af0d20ec00a07c8e7a1c3c1",
    ),
    (
        "mp4",
        "91a68064a0f5b2ef56177b6a950a4c9bd33b88067d20446df19ab79d75ef8a1c",
        "81f59199433da2d5d3e15d356a21d3bf632e1e764f0323cfbe15a6d80b5092be",
    ),
    (
        "mov",
        "16366934b0396add76b50cd53c41906c6c2850719a86a43b2d50916978ad1da0",
        "9c20b861e97bbd8665020f11c1c4f432b17cc6ad3447b7c09c9dc4ce5f5f4199",
    ),
    (
        "m4a",
        "f92040e863142d0f354e4d1bc7635412ac9657578c29f212580eaca3274bc878",
        "8d0bf3751f362110f94cb8c106597b4c662d1191ba9109fcbb5065289771a510",
    ),
    (
        "pcm-gaps",
        "8077e0e213ce27d7d3a708739cca9383f5ebc68e5ebb252065a839392fa8cdc3",
        "32de284ca3748bf782a409034ee040af0da8963e41aa8af15b16d105e2cdf9dd",
    ),
    (
        "pcm-contiguous",
        "2bdebd3fa8d7f3342a752d66db42adf8eafdece0c5be0d495fde50d355254a4a",
        "ab8f000efbae944ca990ebb386a10a610fb4dbb5717d7dc9c7cd0f5ae51e43d1",
    ),
    (
        "opus-edited",
        "1fc56cc08ee1d61f635fa12b7e360843d80dc73ac0b851a0ec93536b5014a177",
        "874ce4cd5c1af38737061536939ea04c4fdc0cc3a83a81a1940a01858869b579",
    ),
];

#[test]
fn probes_and_audio_samples_are_the_expanded_tables_ones() {
    let dir = tempfile::tempdir().unwrap();
    let mut got = Vec::new();
    for (name, write) in files() {
        let path = dir.path().join(name);
        write(&path);
        let (p, s) = digests(&path);
        got.push((name, p, s));
    }
    if std::env::var_os("FIN_GOLDEN_PRINT").is_some() {
        for (n, p, s) in &got {
            eprintln!("    (\"{n}\", \"{p}\", \"{s}\"),");
        }
    }
    let want: Vec<_> = GOLDEN
        .iter()
        .map(|(n, p, s)| (*n, p.to_string(), s.to_string()))
        .collect();
    assert_eq!(got, want);
}

/// A PCM MOV far past the in-process limit probes in process, and its samples read where the
/// table puts them: first, middle and last.
#[test]
fn a_long_pcm_mov_stays_in_process_and_reads_its_samples() {
    let dir = tempfile::tempdir().unwrap();
    let frames = 3 * IN_PROCESS_MAX_SAMPLES + 17;
    for gap in [0, 16] {
        let path = dir.path().join(format!("long-{gap}.mov"));
        write_pcm_mov(&path, frames, 1024, gap);
        let p = probe(&path).unwrap_or_else(|e| panic!("{gap}: {e:?} {}", in_process_limit(&e)));
        let audio = p.audio.unwrap();
        assert_eq!((audio.sample_rate, audio.channels), (48_000, 2));
        assert_eq!(
            p.duration.unwrap(),
            fin_core::Rational::new(i64::from(frames), 48_000).unwrap()
        );
        let mut d = Demuxer::open(
            BufReader::new(File::open(&path).unwrap()),
            &Limits::default(),
        )
        .unwrap();
        let a = d.audio().unwrap();
        let track = a.track;
        assert_eq!(a.sample_count(), frames as usize);
        let first = a.sample(0).unwrap().offset;
        let mut buf = Vec::new();
        for i in [0, 1, 1023, 1024, frames / 2, frames - 1] {
            let s = d.audio().unwrap().sample(i as usize).unwrap();
            let chunk = u64::from(i / 1024);
            let want = first + u64::from(i) * 4 + chunk * u64::from(gap);
            assert_eq!(
                (s.offset, s.size, s.dts, s.duration),
                (want, 4, i64::from(i), 1),
                "{gap}: {i}"
            );
            assert_eq!((s.cts, s.keyframe), (i64::from(i), true));
            d.read_sample(track, i, &mut buf).unwrap();
            assert_eq!(buf, i.to_le_bytes(), "{gap}: {i}");
        }
        assert!(d.audio().unwrap().sample(frames as usize).is_none());
    }
}

/// A uniform table whose chunks are scattered one sample each costs a run a sample: past the
/// in-process limit it still goes to the worker, which reads it.
#[test]
fn scattered_chunks_count_against_the_limit_and_go_to_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scattered.mov");
    write_pcm_mov(&path, IN_PROCESS_MAX_SAMPLES + 1, 1, 1);
    let e = probe(&path).unwrap_err();
    assert!(in_process_limit(&e), "{e:?}");
    let there =
        fin_probe::probe_file_in_worker(&mut File::open(&path).unwrap(), &path, None).unwrap();
    assert_eq!(there.fingerprint, e.details["fingerprint"]);
}

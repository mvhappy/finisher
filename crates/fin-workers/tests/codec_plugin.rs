//! The media worker's process codec client (plan 8H Task 28; pl §10.1, media §6.5) against the
//! echo backend (`crates/fin-plugin-test/fixtures/codec-echo`), run as a real helper process
//! (`fin-workers --helper codec-echo:ok`): requests, packets and frames through the two `fin-shm`
//! rings in a job directory laid out as 5C lays it out (ring files made at their final size,
//! zero-filled), the helper attached with only its rings and its one source file.
//!
//! The client is the worker's own module, compiled into this test by path.
// Tests build and inspect the job directory by path; never a library reader (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use fin_jobs::codec::{self, Decoded};
use fin_jobs::worker::CancelToken;
use fin_jobs::{Attach, CancelReason, Dirs, FileGrant, FileMode, HostMsg, JobError, WorkerMsg};
use fin_plugin_api::manifest::CodecChroma;
use fin_plugin_api::protocol::codec::{
    CodecCaps, CodecOutput, CodecStream, FrameFormat, FrameInfo, PacketInfo, REPLY_SLOT,
    REQUEST_SLOT, ReplyHeader, RequestHeader, TimeBase, decode_message, encode_header,
    encode_message, message_bytes, reply_ring_name, request_ring_name,
};
use fin_shm::{RingReader, RingWriter, SlotState};
use serde_json::{Map, Value, json};

#[path = "../src/media/codec_plugin/mod.rs"]
mod client;

use client::{CodecPlugin, Frame, Options, Packet, ring_specs};

const BIN: &str = env!("CARGO_BIN_EXE_fin-workers");
const HELPER: &str = "codec-echo";
const SLOT: u64 = 64 * 1024;
const WAIT: Duration = Duration::from_secs(10);
/// A gray8 frame of 64 × 32.
const W: u32 = 64;
const H: u32 = 32;
const FRAME: usize = (W * H) as usize;

/// The echo helper's process and the host's end of its pipes.
struct Helper {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Vec<u8>>,
    /// Its stderr, line by line (the echo backend's `codec-echo: stalled`).
    errors: Option<Receiver<String>>,
    seq: u64,
}

impl Helper {
    fn send(&mut self, msg: &HostMsg) {
        self.seq += 1;
        let line = codec::encode(self.seq, msg).unwrap();
        self.stdin.write_all(&line).unwrap();
    }

    fn wait(&mut self, within: Duration) -> ExitStatus {
        // wall-clock: a deadline on the helper's exit, which has no event to block on.
        let until = Instant::now() + within;
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s;
            }
            assert!(
                Instant::now() < until,
                "the helper did not exit within {within:?}"
            );
            // wall-clock: polls the exit status between deadline checks.
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A job directory with the codec rings, its files, and the attached echo helper.
struct Job {
    _dir: tempfile::TempDir,
    root: PathBuf,
    helper: Helper,
}

fn grant(root: &Path, name: &str, mode: FileMode) -> FileGrant {
    let path = name.split('/').fold(root.to_path_buf(), |p, s| p.join(s));
    let bytes = std::fs::symlink_metadata(&path).ok().map(|m| m.len());
    FileGrant {
        name: name.into(),
        path,
        mode,
        bytes,
    }
}

fn zero_file(path: &Path, bytes: u64) {
    std::fs::File::create(path).unwrap().set_len(bytes).unwrap();
}

/// A job holding `files` (name, bytes), the helper granted the rings and `granted` (read).
fn job_with(files: &[(&str, Vec<u8>)], granted: &[&str], prepare: impl FnOnce(&Path)) -> Job {
    job_sized(SLOT, files, granted, prepare)
}

/// [`job_with`] with rings of `slot`-byte slots.
fn job_sized(
    slot: u64,
    files: &[(&str, Vec<u8>)],
    granted: &[&str],
    prepare: impl FnOnce(&Path),
) -> Job {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("job");
    for d in ["in", "out", "helpers/codec-echo/tmp"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let (req, rep) = ring_specs(slot);
    let req_name = request_ring_name(HELPER);
    let rep_name = reply_ring_name(HELPER);
    zero_file(
        &grant(&root, &req_name, FileMode::Read).path,
        req.file_bytes().unwrap(),
    );
    zero_file(
        &grant(&root, &rep_name, FileMode::Read).path,
        rep.file_bytes().unwrap(),
    );
    for (name, bytes) in files {
        std::fs::write(grant(&root, name, FileMode::Read).path, bytes).unwrap();
    }
    prepare(&root);
    let mut grants = vec![
        grant(&root, &req_name, FileMode::Read),
        grant(&root, &rep_name, FileMode::ReadWrite),
    ];
    grants.extend(granted.iter().map(|n| grant(&root, n, FileMode::Read)));
    let mut helper = spawn_helper();
    helper.send(&HostMsg::Attach(Attach {
        job: "j1".into(),
        files: grants,
        dirs: Dirs {
            job: root.clone(),
            tmp: root.join("helpers/codec-echo/tmp"),
        },
    }));
    Job {
        _dir: dir,
        root,
        helper,
    }
}

fn job() -> Job {
    job_with(&[], &[], |_| {})
}

fn spawn_helper() -> Helper {
    let mut child = Command::new(BIN)
        .args(["--helper", "codec-echo:ok"])
        .env_clear()
        .env("FIN_TEST_MARKER", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (etx, errors) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { return };
            if etx.send(line).is_err() {
                return;
            }
        }
    });
    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        let mut r = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            match r.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) if tx.send(line).is_err() => return,
                Ok(_) => {}
            }
        }
    });
    let hello = lines.recv_timeout(WAIT).expect("a hello within 10 s");
    match codec::decode_worker(&hello, 1, false).unwrap() {
        Decoded::Msg(WorkerMsg::Hello(h)) => assert_eq!(h.id.as_deref(), Some(HELPER)),
        other => panic!("a hello first, got {other:?}"),
    }
    Helper {
        stdin: child.stdin.take().unwrap(),
        child,
        lines,
        errors: Some(errors),
        seq: 0,
    }
}

fn connect(job: &Job, cancel: &CancelToken) -> CodecPlugin {
    connect_sized(job, cancel, SLOT)
}

fn connect_sized(job: &Job, cancel: &CancelToken, slot: u64) -> CodecPlugin {
    let opts = Options {
        slot_bytes: slot,
        ..Options::default()
    };
    CodecPlugin::connect(&job.root, HELPER, opts, cancel.clone()).unwrap()
}

fn stream() -> CodecStream {
    CodecStream {
        codec: "hevc".into(),
        profile: Some("main".into()),
        bit_depth: 8,
        chroma: CodecChroma::Mono,
        width: W,
        height: H,
        time_base: TimeBase { num: 1, den: 30 },
        format: FrameFormat::Gray8,
        extradata: 0,
    }
}

fn config(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// Bytes of item `i`: distinct per item and per byte.
fn pattern(i: usize, len: usize) -> Vec<u8> {
    (0..len).map(|b| (i * 31 + b * 7) as u8).collect()
}

fn packet(i: usize) -> Packet {
    Packet {
        info: PacketInfo {
            bytes: FRAME as u32,
            pts: i as i64 * 10,
            dts: None,
            duration: 10,
            keyframe: i == 0,
            stream: 0,
        },
        data: pattern(i, FRAME),
    }
}

fn frame(i: usize) -> Frame {
    Frame {
        info: FrameInfo {
            bytes: FRAME as u32,
            pts: i as i64,
            duration: 1,
            keyframe: false,
        },
        data: pattern(i, FRAME),
    }
}

/// `e` is `HELPER_FAILED {helper: codec-echo, code}` and passes its catalogue row.
fn helper_failed(e: &JobError, code: &str) {
    assert_eq!(e.code, "HELPER_FAILED", "{e:?}");
    assert_eq!(e.details["helper"], HELPER, "{e:?}");
    assert_eq!(e.details["code"], code, "{e:?}");
    let row = fin_errors::find(&e.code).expect("a row");
    (row.check)(&e.details).unwrap_or_else(|why| panic!("{}: {why}", e.details));
}

#[test]
fn decode_round_trip_through_rings() {
    let job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let mut dec = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    assert_eq!(dec.caps().delay, 1);
    // 100 frames of 2 KiB are three times a 64 KiB slot: the client batches them.
    let sent: Vec<Packet> = (0..100).map(packet).collect();
    dec.send(&sent).unwrap();
    let mut got = Vec::new();
    let (frames, eos) = dec.receive(0).unwrap();
    assert!(!eos);
    got.extend(frames);
    dec.flush().unwrap();
    loop {
        let (frames, eos) = dec.receive(16).unwrap();
        assert!(frames.len() <= 16);
        got.extend(frames);
        if eos {
            break;
        }
    }
    assert_eq!(got.len(), 100);
    for (i, f) in got.iter().enumerate() {
        assert_eq!(f.info.pts, i as i64 * 10);
        assert_eq!(f.info.keyframe, i == 0);
        assert_eq!(f.data, pattern(i, FRAME), "frame {i}");
    }
    dec.close().unwrap();
}

#[test]
fn encode_round_trip_through_rings() {
    let job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let mut enc = link
        .encoder(&stream(), &[], config(json!({ "gop": 3 })))
        .unwrap();
    let sent: Vec<Frame> = (0..40).map(frame).collect();
    enc.send(&sent).unwrap();
    enc.flush().unwrap();
    let mut got = Vec::new();
    loop {
        let (packets, eos) = enc.receive(0).unwrap();
        got.extend(packets);
        if eos {
            break;
        }
    }
    assert_eq!(got.len(), 40);
    for (i, p) in got.iter().enumerate() {
        assert_eq!((p.info.pts, p.info.dts), (i as i64, Some(i as i64)));
        assert_eq!(p.info.keyframe, i % 3 == 0, "packet {i}");
        assert_eq!(p.data, pattern(i, FRAME), "packet {i}");
    }
    enc.close().unwrap();
}

#[test]
fn demux_reads_only_granted_file() {
    let source = pattern(7, 10_000);
    let secret = b"not for the plugin".to_vec();
    let job = job_with(
        &[("in/source.bin", source.clone()), ("in/secret.bin", secret)],
        &["in/source.bin"],
        |_| {},
    );
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let mut dmx = link.demuxer("in/source.bin").unwrap();
    assert_eq!(dmx.container(), "echo");
    assert_eq!(dmx.streams().len(), 1);
    let mut read = Vec::new();
    loop {
        let (packets, eos) = dmx.read(2).unwrap();
        assert!(packets.len() <= 2);
        read.extend(packets.into_iter().flat_map(|p| p.data));
        if eos {
            break;
        }
    }
    assert_eq!(read, source);
    dmx.close().unwrap();
    // Not granted, outside the job, the rings themselves: refused by name, never opened.
    for name in [
        "in/secret.bin",
        "../job/in/secret.bin",
        "/etc/passwd",
        &request_ring_name(HELPER),
    ] {
        let e = link
            .demuxer(name)
            .err()
            .unwrap_or_else(|| panic!("{name} opened"));
        helper_failed(&e, "PLUGIN_PERMISSION_DENIED");
    }
    // The helper is still serving.
    link.demuxer("in/source.bin").unwrap().close().unwrap();
}

#[cfg(unix)]
#[test]
fn demux_refuses_a_granted_name_that_is_a_link() {
    let job = job_with(
        &[("in/secret.bin", b"secret".to_vec())],
        &["in/linked.bin"],
        |root| {
            std::os::unix::fs::symlink(root.join("in/secret.bin"), root.join("in/linked.bin"))
                .unwrap()
        },
    );
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let e = link
        .demuxer("in/linked.bin")
        .err()
        .expect("a link is refused");
    helper_failed(&e, "PLUGIN_PROTOCOL");
    assert!(e.message.contains("link"), "{}", e.message);
}

#[test]
fn flush_and_close_release_rings() {
    let job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let mut d1 = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    d1.send(&(0..3).map(packet).collect::<Vec<_>>()).unwrap();
    let (early, eos) = d1.receive(0).unwrap();
    assert_eq!((early.len(), eos), (2, false), "one packet held (delay 1)");
    d1.flush().unwrap();
    let (rest, eos) = d1.receive(0).unwrap();
    assert_eq!(
        (rest.len(), eos),
        (1, true),
        "the flush gives back what was held"
    );
    assert_eq!(d1.receive(0).unwrap(), (vec![], true), "eos stays eos");
    d1.close().unwrap();
    // The echo backend holds two sessions at most: closed and dropped ones are released.
    let d2 = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    let d3 = link.encoder(&stream(), &[], config(json!({}))).unwrap();
    let full = link
        .decoder(&stream(), &[], config(json!({})))
        .err()
        .expect("a third session");
    helper_failed(&full, "PLUGIN_COMMAND_FAILED");
    drop(d2);
    let d4 = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    d3.close().unwrap();
    drop(d4);
    // A new client on the same rings (a fresh epoch) finds them free.
    drop(link);
    let again = connect(&job, &cancel);
    let mut d5 = again.decoder(&stream(), &[], config(json!({}))).unwrap();
    d5.send(&[packet(0)]).unwrap();
    d5.flush().unwrap();
    let (frames, eos) = d5.receive(0).unwrap();
    assert_eq!((frames.len(), eos), (1, true));
    let _ = again.encoder(&stream(), &[], config(json!({}))).unwrap();
}

#[test]
fn crash_mid_stream_fails_job_typed() {
    let mut job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let mut dec = link
        .decoder(&stream(), &[], config(json!({ "crashAfterPackets": 2 })))
        .unwrap();
    dec.send(&[packet(0), packet(1)]).unwrap();
    let t = Instant::now();
    let e = dec.send(&[packet(2)]).expect_err("the helper crashed");
    // wall-clock: the crash must fail the call promptly, not at the request timeout.
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    helper_failed(&e, "WORKER_CRASHED");
    assert!(!job.helper.wait(WAIT).success());
    // Every later call fails the same way at once.
    let again = dec.receive(0).expect_err("still failed");
    helper_failed(&again, "WORKER_CRASHED");
    // Nothing to send, or too much for a slot: the link's failure still comes first.
    helper_failed(&dec.send(&[]).expect_err("failed"), "WORKER_CRASHED");
    let big = Packet {
        info: packet(0).info,
        data: vec![0; 2 * SLOT as usize],
    };
    helper_failed(&dec.send(&[big]).expect_err("failed"), "WORKER_CRASHED");
    drop(dec);
}

#[test]
fn cancel_within_2s() {
    let mut job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let mut dec = link
        .decoder(&stream(), &[], config(json!({ "stallFrames": true })))
        .unwrap();
    dec.send(&[packet(0), packet(1)]).unwrap();
    let canceller = cancel.clone();
    let errors = job.helper.errors.take().unwrap();
    let at = std::thread::spawn(move || {
        // The backend says it is in the stalled read: the cancel lands while it is in flight.
        loop {
            let line = errors.recv_timeout(WAIT).expect("the backend stalls");
            if line.contains("codec-echo: stalled") {
                break;
            }
        }
        canceller.cancel(CancelReason::Cancel);
        Instant::now()
    });
    let e = dec.receive(0).expect_err("cancelled");
    let back = Instant::now();
    let cancelled_at = at.join().unwrap();
    assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
    assert!(back.duration_since(cancelled_at) < Duration::from_secs(2));
    drop(dec);
    // `shutdown` reaches the stalled backend through its cancel: the helper exits 0 within 2 s.
    let t = Instant::now();
    job.helper.send(&HostMsg::Shutdown {});
    assert_eq!(job.helper.wait(Duration::from_secs(2)).code(), Some(0));
    // wall-clock: the 2 s cancel bound is what this test checks.
    assert!(t.elapsed() < Duration::from_secs(2));
    let _ = job.helper.lines.try_recv();
}

#[test]
fn demux_refuses_any_file_beside_a_second_read_grant() {
    let job = job_with(
        &[
            ("in/source.bin", pattern(1, 100)),
            ("in/metadata.bin", b"{}".to_vec()),
        ],
        &["in/source.bin", "in/metadata.bin"],
        |_| {},
    );
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    // Which grant is the job's one source is unknown: neither is opened.
    for name in ["in/metadata.bin", "in/source.bin"] {
        let e = link
            .demuxer(name)
            .err()
            .unwrap_or_else(|| panic!("{name} opened"));
        helper_failed(&e, "PLUGIN_PERMISSION_DENIED");
    }
}

#[test]
fn demux_metadata_is_checked_at_the_client() {
    for (head, at_open) in [
        (fin_codec_echo::DEN0, true),
        (fin_codec_echo::DUP, true),
        (fin_codec_echo::STRAY, false),
    ] {
        let mut source = head.to_vec();
        source.extend(pattern(2, 100));
        let job = job_with(&[("in/source.bin", source)], &["in/source.bin"], |_| {});
        let cancel = CancelToken::new();
        let link = connect(&job, &cancel);
        if at_open {
            // Three times over two sessions at most: a refused demuxer's session was closed.
            for _ in 0..3 {
                let e = link.demuxer("in/source.bin").err().expect("refused");
                helper_failed(&e, "PLUGIN_OUTPUT_INVALID");
            }
        } else {
            let mut dmx = link.demuxer("in/source.bin").unwrap();
            let e = dmx.read(0).expect_err("a stream it did not list");
            helper_failed(&e, "PLUGIN_OUTPUT_INVALID");
        }
    }
}

#[test]
fn a_backend_error_ends_its_session_only() {
    let job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    // A send that fails after the batch's first packet went in: the session is over.
    let mut dec = link
        .decoder(&stream(), &[], config(json!({ "failSendAt": 1 })))
        .unwrap();
    let e = dec
        .send(&(0..3).map(packet).collect::<Vec<_>>())
        .expect_err("refused");
    helper_failed(&e, "PLUGIN_COMMAND_FAILED");
    assert!(e.message.contains("packet 1 refused"), "{}", e.message);
    for again in [dec.send(&[packet(3)]), dec.flush()] {
        let e = again.expect_err("the session ended");
        assert!(e.message.contains("packet 1 refused"), "{}", e.message);
    }
    let e = dec.receive(0).expect_err("the session ended");
    assert!(e.message.contains("packet 1 refused"), "{}", e.message);
    // Nothing to send still answers the session's end.
    let e = dec.send(&[]).expect_err("the session ended");
    assert!(e.message.contains("packet 1 refused"), "{}", e.message);
    dec.close().unwrap();
    // A read that fails after a frame came out: that frame is not silently skipped.
    let mut dec = link
        .decoder(&stream(), &[], config(json!({ "failNextAfter": 1 })))
        .unwrap();
    dec.send(&(0..4).map(packet).collect::<Vec<_>>()).unwrap();
    for _ in 0..2 {
        let e = dec.receive(0).expect_err("the read failed");
        helper_failed(&e, "PLUGIN_COMMAND_FAILED");
        assert!(e.message.contains("frame 1 lost"), "{}", e.message);
    }
    dec.close().unwrap();
    // The helper and a new session go on.
    let mut ok = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    ok.send(&[packet(0)]).unwrap();
    ok.flush().unwrap();
    assert_eq!(ok.receive(0).unwrap().0.len(), 1);
}

#[test]
fn headers_bound_batches_and_errors() {
    // A 1 MiB slot holds thousands of 1-byte frames whose metadata is over a 256 KiB header.
    const BIG: u64 = 1 << 20;
    const N: usize = 4000;
    let job = job_sized(BIG, &[], &[], |_| {});
    let cancel = CancelToken::new();
    let link = connect_sized(&job, &cancel, BIG);
    let mut enc = link.encoder(&stream(), &[], config(json!({}))).unwrap();
    let base = i64::MAX - N as i64;
    let frames: Vec<Frame> = (0..N)
        .map(|i| Frame {
            info: FrameInfo {
                bytes: 1,
                pts: base + i as i64,
                duration: u32::MAX,
                keyframe: true,
            },
            data: vec![i as u8],
        })
        .collect();
    enc.send(&frames).unwrap();
    enc.flush().unwrap();
    let (mut got, mut replies) = (Vec::new(), 0);
    loop {
        let (packets, eos) = enc.receive(0).unwrap();
        replies += 1;
        got.extend(packets);
        if eos {
            break;
        }
    }
    // 4000 items fit one reply's item count and its slot, not its header.
    assert!(replies >= 2, "{replies} replies");
    assert_eq!(got.len(), N);
    for (i, p) in got.iter().enumerate() {
        assert_eq!((p.info.pts, p.data[0]), (base + i as i64, i as u8));
    }
    enc.close().unwrap();
    // An error far over a header answers its call, bounded; the helper goes on.
    let mut dec = link
        .decoder(&stream(), &[], config(json!({ "hugeError": true })))
        .unwrap();
    let e = dec.send(&[packet(0)]).expect_err("refused");
    helper_failed(&e, "PLUGIN_COMMAND_FAILED");
    assert!(e.message.len() < 8192, "{}", e.message.len());
    dec.close().unwrap();
    let mut ok = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    ok.send(&[packet(0)]).unwrap();
    ok.flush().unwrap();
    assert_eq!(ok.receive(0).unwrap().0.len(), 1);
}

#[test]
fn the_sandbox_knows_the_request_ring_by_name() {
    // `fin-sandbox` grants a codec helper this one file of `out/` read-only, by `fin-jobs`' name.
    assert_eq!(
        fin_jobs::HelperKind::Codec.worker_ring(HELPER),
        Some(request_ring_name(HELPER))
    );
    assert_eq!(fin_jobs::HelperKind::Plugin.worker_ring(HELPER), None);
}

#[test]
fn an_open_reply_over_a_header_keeps_no_session() {
    let mut source = fin_codec_echo::HUGE.to_vec();
    source.extend(pattern(3, 100));
    let job = job_with(&[("in/source.bin", source)], &["in/source.bin"], |_| {});
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    // Three refusals over two sessions at most: none was kept.
    for _ in 0..3 {
        let e = link.demuxer("in/source.bin").err().expect("refused");
        helper_failed(&e, "PLUGIN_OUTPUT_INVALID");
    }
    let mut a = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    let _b = link.encoder(&stream(), &[], config(json!({}))).unwrap();
    a.send(&[packet(0)]).unwrap();
    a.flush().unwrap();
    assert_eq!(a.receive(0).unwrap().0.len(), 1);
}

#[test]
fn a_deep_error_answers_its_call_and_the_link_goes_on() {
    let job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    let mut other = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    other.send(&[packet(0)]).unwrap();
    let mut deep = link
        .decoder(&stream(), &[], config(json!({ "deepError": true })))
        .unwrap();
    let e = deep.send(&[packet(0)]).expect_err("refused");
    helper_failed(&e, "PLUGIN_COMMAND_FAILED");
    assert!(e.message.contains("a deep error"), "{}", e.message);
    // The other session on the same helper still works.
    other.send(&[packet(1)]).unwrap();
    other.flush().unwrap();
    assert_eq!(other.receive(0).unwrap().0.len(), 2);
}

#[test]
fn a_broken_link_answers_before_an_ended_session() {
    let job = job();
    let cancel = CancelToken::new();
    let link = connect(&job, &cancel);
    // Session A ends on its backend's error.
    let mut a = link
        .decoder(&stream(), &[], config(json!({ "failSendAt": 0 })))
        .unwrap();
    let e = a.send(&[packet(0)]).expect_err("refused");
    helper_failed(&e, "PLUGIN_COMMAND_FAILED");
    // Then the helper crashes under session B.
    let mut b = link
        .decoder(&stream(), &[], config(json!({ "crashAfterPackets": 0 })))
        .unwrap();
    helper_failed(
        &b.send(&[packet(0)]).expect_err("crashed"),
        "WORKER_CRASHED",
    );
    // A's calls answer the link's failure, not its own older error.
    helper_failed(&a.send(&[]).expect_err("broken"), "WORKER_CRASHED");
    helper_failed(&a.flush().expect_err("broken"), "WORKER_CRASHED");
    helper_failed(&a.receive(0).expect_err("broken"), "WORKER_CRASHED");
}

#[test]
fn crash_after_reply_without_liveness_uses_stale_not_start_grace() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("job");
    std::fs::create_dir_all(root.join("out")).unwrap();
    let (req_spec, rep_spec) = ring_specs(SLOT);
    let req_path = grant(&root, &request_ring_name(HELPER), FileMode::Read).path;
    let rep_path = grant(&root, &reply_ring_name(HELPER), FileMode::ReadWrite).path;
    let req_cap = req_spec.file_bytes().unwrap();
    let rep_cap = rep_spec.file_bytes().unwrap();
    zero_file(&req_path, req_cap);
    zero_file(&rep_path, rep_cap);

    let cancel = CancelToken::new();
    let opts = Options {
        slot_bytes: SLOT,
        request_timeout: Duration::from_secs(30),
        start_grace: Duration::from_secs(10),
        stale: Duration::from_millis(150),
    };
    let link = CodecPlugin::connect(&root, HELPER, opts, cancel).unwrap();

    // A helper that answers `codec.open` without ever writing `ALIVE_SLOT`, then exits.
    let fake = std::thread::spawn(move || {
        let mut writer = RingWriter::open_sized(&rep_path, rep_spec, rep_cap).unwrap();
        let mut reader = RingReader::open_untrusted(&req_path, req_cap).unwrap();
        let mut buf = Vec::new();
        // wall-clock: deadline on the test's own codec.open request arriving in the ring.
        let until = Instant::now() + WAIT;
        loop {
            if matches!(
                reader.read_slot(REQUEST_SLOT, &mut buf).unwrap(),
                SlotState::Ready { .. }
            ) {
                break;
            }
            assert!(Instant::now() < until, "request never arrived");
            // wall-clock: polls the ring between deadline checks.
            std::thread::sleep(Duration::from_millis(1));
        }
        let (req, _) = decode_message::<RequestHeader>(&buf).unwrap();
        let reply = ReplyHeader {
            epoch: req.epoch,
            id: req.id,
            result: Some(CodecOutput::Opened {
                session: 1,
                caps: CodecCaps::default(),
            }),
            error: None,
        };
        let json = encode_header(&reply).unwrap();
        let len = message_bytes(&json, 0);
        writer
            .write_slot_with(REPLY_SLOT, len, |out| encode_message(&json, &[], out))
            .unwrap();
    });

    let mut dec = link.decoder(&stream(), &[], config(json!({}))).unwrap();
    fake.join().unwrap();
    let t = Instant::now();
    let e = dec.send(&[packet(0)]).expect_err("the fake helper stopped");
    // wall-clock: stale (150 ms) governs after a reply, not start_grace (10 s).
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    helper_failed(&e, "WORKER_CRASHED");
}

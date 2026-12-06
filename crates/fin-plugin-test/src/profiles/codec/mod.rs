//! The `codec` profile for decoders (media §13.5, pl §10.1; plan 8H Task 29). A backend passes
//! when it:
//! - decodes the generated fixture set ([`fixtures`]) to the right frame ids, and to the T3
//!   reference's bytes where it claims bit-exactness (`bitExact`);
//! - seeks to any frame within its declared `seekCost`: a session fed from the frame itself
//!   (`frame`), from the nearest earlier key frame (`keyframe`) or from the start (`stream`)
//!   gives that frame;
//! - reports its capabilities truthfully against the fixtures: every fixture its `decode`
//!   entries cover opens and decodes, the session's `bitExact` is the manifest's, and it never
//!   holds more packets than its `delay`;
//! - survives truncated and corrupt input with typed errors (no crash, hang or protocol break)
//!   and decodes again afterwards;
//! - answers a cancel within 2 s, and (a helper) stops within 2 s of its `shutdown`;
//! - keeps `fin-shm`'s ring rules ([`process`], a helper only): nothing written outside its
//!   ring or past a slot, no reply but to the request published, slots released in order.
//!
//! What is tested is a [`Subject`]: a code plugin's backend as the media worker reaches it
//! ([`process::PluginSubject`]: the worker's own client over the two rings, the helper started
//! as finisherd starts it), or a built-in decoder in process (the CI job's adapters over
//! `fin-codecs`, `tests/codec_profile/builtin.rs`). [`check`] runs the checks; [`run`] is
//! `fin-plugin test --profile codec`.
//!
//! Encoders ([`encode`], plan 8H Task 30) round-trip within T5 with exact frame counts and the
//! requested GOP, checked from the bitstream's key frames; [`run`] checks every `encode` entry
//! too, a plugin's own decoder of the codec its reference.

pub mod bitstream;
mod checks;
pub mod encode;
pub mod fixtures;
pub mod process;
mod rings;

use fin_jobs::JobError;
use fin_jobs::worker::CancelToken;
use fin_plugin_api::manifest::{CodecBackendCaps, CodecBackendContribution, SeekCost};
pub use fin_plugin_api::protocol::codec::{
    CodecCaps, CodecStream, FrameFormat, FrameInfo, PacketInfo, TimeBase,
};
use serde_json::json;

use crate::plugin::{Plugin, Program};
use crate::{Finding, HarnessError, Report};

pub use checks::check;

/// What the backend says it does: a plugin's manifest entry, or a built-in's registry facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub id: String,
    pub decode: Vec<CodecBackendCaps>,
    pub bit_exact: bool,
    pub seek_cost: Option<SeekCost>,
}

impl Declared {
    pub fn of(c: &CodecBackendContribution) -> Declared {
        Declared {
            id: c.id.clone(),
            decode: c.decode.clone(),
            bit_exact: c.bit_exact,
            seek_cost: c.seek_cost,
        }
    }

    /// Whether a `decode` entry covers `s`: its codec, bit depth and chroma, and its profile
    /// when the entry lists profiles.
    pub fn covers(&self, s: &CodecStream) -> bool {
        self.decode.iter().any(|c| {
            c.codec == s.codec
                && c.bit_depths.contains(&s.bit_depth)
                && c.chroma.contains(&s.chroma)
                && (c.profiles.is_empty()
                    || s.profile.as_ref().is_none_or(|p| c.profiles.contains(p)))
        })
    }
}

/// A packet: its metadata and bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub info: PacketInfo,
    pub data: Vec<u8>,
}

/// A decoded frame in the stream's [`FrameFormat`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub info: FrameInfo,
    pub data: Vec<u8>,
}

/// How a fixture's frames are identified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ids {
    /// Each picture carries its frame id ([`fixtures::frame_id`]), equal to its pts.
    Pattern,
    /// Frame `pts` is the one whose digest is the reference's `pts`th (a conformance vector,
    /// whose pictures carry no code).
    Reference,
}

/// A fixture's T3 reference: each frame's digest, by pts.
#[derive(Debug, Clone)]
pub struct Reference {
    /// The digest of one frame's bytes (hex).
    pub digest: fn(&[u8]) -> String,
    pub frames: Vec<String>,
}

/// One encoded stream: its packets in decode order (the generated fixtures have no reordering,
/// so decode order is presentation order and packet `i` has pts `i`).
#[derive(Debug, Clone)]
pub struct Fixture {
    pub name: String,
    pub stream: CodecStream,
    pub extradata: Vec<u8>,
    pub packets: Vec<Packet>,
    pub ids: Ids,
    pub reference: Option<Reference>,
}

impl Fixture {
    /// The id `frame` carries, or `None` when it carries none.
    pub fn id_of(&self, frame: &Frame) -> Option<u32> {
        match self.ids {
            Ids::Pattern => fixtures::frame_id(&frame.data, &self.stream),
            Ids::Reference => {
                let r = self.reference.as_ref()?;
                let d = (r.digest)(&frame.data);
                let expected = usize::try_from(frame.info.pts).ok();
                if expected.and_then(|i| r.frames.get(i)) == Some(&d) {
                    return expected.map(|i| i as u32);
                }
                r.frames.iter().position(|f| *f == d).map(|i| i as u32)
            }
        }
    }
}

/// A backend under test.
pub trait Subject {
    /// Opens a decode session for `fixture`'s stream; `cancel` is the session's job cancel.
    fn open(
        &mut self,
        fixture: &Fixture,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Session + '_>, JobError>;

    /// Process-level findings since the last audit (a helper's ring rules).
    fn audit(&mut self) -> Vec<Finding> {
        Vec::new()
    }

    /// Ends the backend after a cancel (a helper's `shutdown`); the next `open` starts it
    /// again. [`check`] times it against the 2 s bound.
    fn stop(&mut self) -> Result<(), JobError> {
        Ok(())
    }
}

/// An open decode session.
pub trait Session {
    /// The capabilities the session reported when it opened.
    fn caps(&self) -> CodecCaps;
    fn send(&mut self, packets: &[Packet]) -> Result<(), JobError>;
    /// The frames ready now, and whether the stream ended (only after [`Session::flush`]).
    fn receive(&mut self) -> Result<(Vec<Frame>, bool), JobError>;
    /// The end of the input: what the session holds comes out, then the end.
    fn flush(&mut self) -> Result<(), JobError>;
}

/// What one backend's run checked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub findings: Vec<Finding>,
    /// The fixtures decoded.
    pub fixtures: Vec<String>,
    /// The streams encoded ([`encode::check_encoder`]).
    pub encoded: Vec<String>,
    /// Fixtures or checks left out, and why.
    pub skipped: Vec<String>,
}

/// `fin-plugin test --profile codec`: every `codecBackends` entry that decodes, through the
/// plugin's executable as a codec helper, on fixtures its own encoder makes from the generated
/// pictures (the harness links no codec: a codec it cannot encode is skipped, and named); and
/// every entry that encodes, its own decoder of the codec the round trip's reference (none: the
/// round trip is skipped, and named).
pub fn run(plugin: &Plugin) -> Result<Report, HarnessError> {
    let Program::Native { exe } = &plugin.program else {
        return Err(HarnessError::new(
            "PLUGIN_RUNTIME_UNAVAILABLE",
            "a codec backend runs as a native helper; this plugin's runtime is node",
        )
        .with("reason", "notNative"));
    };
    let backends = plugin
        .manifest
        .contributes
        .codec_backends
        .clone()
        .unwrap_or_default();
    let exe = exe.clone();
    let out = run_backends(&backends, &mut || process::program(exe.clone()));
    let mut report = report(plugin, out);
    crate::scrub_findings(&mut report.findings, plugin);
    Ok(report)
}

/// [`run`]'s checks over `backends`, each through a helper `launch` starts.
pub fn run_backends(
    backends: &[CodecBackendContribution],
    launch: &mut dyn FnMut() -> process::Launch,
) -> Outcome {
    let mut out = Outcome::default();
    for b in backends.iter().filter(|b| !b.decode.is_empty()) {
        let mut subject = process::PluginSubject::new(launch(), process::Options::default());
        let (set, skipped) = subject.fixtures(b);
        out.skipped
            .extend(skipped.into_iter().map(|s| format!("{}: {s}", b.id)));
        let one = check(&mut subject, &Declared::of(b), &set);
        out.findings.extend(one.findings);
        out.fixtures
            .extend(one.fixtures.into_iter().map(|f| format!("{}: {f}", b.id)));
        out.skipped
            .extend(one.skipped.into_iter().map(|s| format!("{}: {s}", b.id)));
    }
    for b in backends.iter().filter(|b| !b.encode.is_empty()) {
        let mut subject = process::PluginSubject::new(launch(), process::Options::default());
        if !b.decode.is_empty() {
            subject = subject.with_decoder(Declared::of(b));
        }
        let one = encode::check_encoder(&mut subject, &encode::EncodeDeclared::of(b));
        out.findings.extend(one.findings);
        out.encoded
            .extend(one.encoded.into_iter().map(|f| format!("{}: {f}", b.id)));
        out.skipped
            .extend(one.skipped.into_iter().map(|s| format!("{}: {s}", b.id)));
    }
    // Nothing tested and nothing found (a backend that failed to open has its finding).
    if out.fixtures.is_empty() && out.encoded.is_empty() && out.findings.is_empty() {
        out.findings.push(finding(
            "caps",
            "CODEC_NO_FIXTURE",
            None,
            "no declared decoder or encoder could be tested: the harness makes a decoder's fixture with the backend's own encoder of the same codec",
            json!({ "skipped": out.skipped }),
        ));
    }
    out
}

fn report(plugin: &Plugin, out: Outcome) -> Report {
    Report {
        ok: out.findings.is_empty(),
        profile: "codec",
        plugin: plugin.name(),
        runtime: plugin.program.runtime(),
        fixture: json!({
            "source": "generated",
            "fixtures": out.fixtures,
            "encoded": out.encoded,
            "skipped": out.skipped,
        }),
        commands: Vec::new(),
        hooks: Vec::new(),
        analyzers: Vec::new(),
        file_commands: Vec::new(),
        content: Vec::new(),
        ui: None,
        calls: Vec::new(),
        findings: out.findings,
    }
}

/// A finding of check `check`, `command` the fixture it was found on.
pub(crate) fn finding(
    check: &'static str,
    code: &str,
    fixture: Option<&str>,
    message: impl Into<String>,
    details: serde_json::Value,
) -> Finding {
    Finding {
        check,
        code: code.into(),
        command: fixture.map(String::from),
        phase: None,
        message: message.into(),
        details,
    }
}

//! The host's view of one process's stdout (Decisions 3, 4, 9a): `hello` first and once,
//! checked against the request; then every line decoded with `seq` checked, `alive`
//! consumed, messages naming another job refused, and unknown types of a newer plugin answered
//! or dropped. Pure: the reader thread feeds it lines.
//!
//! A process of the `plugin` family speaks plugin protocol 1.0 (arch D46, #312): its first
//! line's `plugin.protocol` is read raw, before the typed decode, so a plugin of another major
//! is refused whatever shape its `hello` has; no field is a pre-release plugin, refused too
//! (`ExitReason::PluginProtocol`). Its `hello.v` is then the frozen [`PLUGIN_WIRE_V`], and
//! leniency to unknown types comes from the plugin protocol's minor, not the envelope's.

use fin_jobs::codec::{self, Decoded};
use fin_jobs::msg_worker::Role as HelloRole;
use fin_jobs::plugin_wire::{
    PLUGIN_PROTOCOL, PLUGIN_PROTOCOL_MAJOR, PLUGIN_PROTOCOL_MINOR, PLUGIN_WIRE_V, parse_protocol,
};
use fin_jobs::{Hello, PROTOCOL, WorkerMsg};
use serde_json::Value;

use crate::exit::ExitReason;

// Plugin major 1 froze the envelope's `v`: an envelope bump needs a plugin adapter first.
const _: () = assert!(PLUGIN_WIRE_V == PROTOCOL);

/// What a process was spawned as, for its `hello`.
pub(crate) struct Expect {
    /// `Program::Bundled`: the envelope must match exactly (Decision 3).
    pub bundled: bool,
    /// The spawn's family is `plugin`: plugin protocol 1.0 rules (arch D46).
    pub plugin: bool,
    pub helper: bool,
    /// The self-sandbox profile requested, which `hello.selfSandbox` must equal.
    pub self_sandbox: Option<String>,
    /// `hello.selfSandbox: "none"` is accepted for a requested profile only when the host's own
    /// mechanism is disabled (F2, [`crate::HostOptions::unconfined_ok`]).
    pub unconfined_ok: bool,
    pub host_minor: u32,
}

/// What to do with a line.
#[derive(Debug, PartialEq)]
pub(crate) enum Frame {
    Hello(Hello),
    Msg(WorkerMsg),
    /// `alive`: consumed here.
    Alive,
    /// An unknown type from a newer plugin, with an `id`: reply `UNKNOWN_MESSAGE`.
    ReplyUnknown(u64),
    /// An unknown type from a newer plugin, without an `id`: dropped and counted.
    DropUnknown,
    /// Kill the process with this reason.
    Fail(ExitReason),
}

pub(crate) struct Framing {
    expect: Expect,
    seq: u64,
    hello: bool,
    lenient: bool,
    /// A plugin's protocol minor, read from its raw `hello`.
    plugin_minor: Option<u32>,
    pub dropped: u64,
}

fn protocol(what: &str) -> Frame {
    Frame::Fail(ExitReason::ProtocolError(what.to_owned()))
}

impl Framing {
    pub fn new(expect: Expect) -> Framing {
        Framing {
            expect,
            seq: 0,
            hello: false,
            lenient: false,
            plugin_minor: None,
            dropped: 0,
        }
    }

    /// A line over the cap.
    pub fn too_long(&mut self) -> Frame {
        protocol("long")
    }

    /// One line; `job` is the job last started on (or attached to) this process.
    pub fn line(&mut self, line: &[u8], job: Option<&str>) -> Frame {
        self.seq += 1;
        if !self.hello && self.expect.plugin {
            match peek_plugin_protocol(line) {
                None => {}
                Some(Ok(minor)) => self.plugin_minor = Some(minor),
                Some(Err(plugin)) => {
                    return Frame::Fail(ExitReason::PluginProtocol {
                        host: PLUGIN_PROTOCOL.to_owned(),
                        plugin,
                    });
                }
            }
        }
        let decoded = match codec::decode_worker(line, self.seq, self.lenient) {
            Ok(d) => d,
            Err(e) => return protocol(e.what()),
        };
        let msg = match decoded {
            Decoded::Msg(m) => m,
            Decoded::Unknown { id: Some(id), .. } => return Frame::ReplyUnknown(id),
            Decoded::Unknown { id: None, .. } => {
                self.dropped += 1;
                return Frame::DropUnknown;
            }
        };
        if !self.hello {
            return match msg {
                WorkerMsg::Hello(h) => self.check_hello(h),
                _ => protocol("order"),
            };
        }
        match msg {
            WorkerMsg::Hello(_) => protocol("hello"),
            WorkerMsg::Alive {} => Frame::Alive,
            m => match m.job() {
                Some(j) if Some(j) != job => protocol("otherJob"),
                _ => Frame::Msg(m),
            },
        }
    }

    fn check_hello(&mut self, h: Hello) -> Frame {
        let want_v = if self.expect.plugin {
            PLUGIN_WIRE_V
        } else {
            PROTOCOL
        };
        if h.v != want_v {
            return Frame::Fail(ExitReason::ProtocolMismatch {
                expected: format!("v{want_v}"),
                got: format!("v{}", h.v),
            });
        }
        let want_role = if self.expect.helper {
            HelloRole::Helper
        } else {
            HelloRole::Worker
        };
        if h.role != want_role {
            return protocol("role");
        }
        if self.expect.bundled && h.envelope.as_deref() != Some(fin_jobs::envelope_id()) {
            return Frame::Fail(ExitReason::ProtocolMismatch {
                expected: fin_jobs::envelope_id().to_owned(),
                got: h.envelope.unwrap_or_else(|| "none".to_owned()),
            });
        }
        // A requested profile, or `none` where the mechanism is disabled on this host (F2): the
        // process runs unconfined and says so. Anything else is a protocol error.
        let unconfined = self.expect.unconfined_ok
            && self.expect.self_sandbox.is_some()
            && h.self_sandbox.as_deref() == Some(fin_jobs::sandbox::NONE);
        if h.self_sandbox != self.expect.self_sandbox && !unconfined {
            return protocol("selfSandbox");
        }
        self.hello = true;
        self.lenient = match self.plugin_minor {
            Some(minor) => minor > PLUGIN_PROTOCOL_MINOR,
            None => !self.expect.bundled && h.minor > self.expect.host_minor,
        };
        Frame::Hello(h)
    }
}

/// A plugin's first line, read raw: `None` when it is no `hello` object (the typed decode then
/// refuses it), `Ok(minor)` for plugin major 1, and `Err(what it named)` otherwise:
/// `prerelease` without `plugin.protocol`, the text of another major or of a malformed value.
fn peek_plugin_protocol(line: &[u8]) -> Option<Result<u32, String>> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let v: Value = serde_json::from_slice(line).ok()?;
    if v.get("t").and_then(Value::as_str) != Some("hello") {
        return None;
    }
    Some(match v.get("plugin").and_then(|p| p.get("protocol")) {
        None => Err("prerelease".to_owned()),
        Some(Value::String(s)) => match parse_protocol(s) {
            Some((PLUGIN_PROTOCOL_MAJOR, minor)) => Ok(minor),
            _ => Err(s.clone()),
        },
        Some(other) => Err(other.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_jobs::msg_worker::KindVersion;
    use fin_jobs::plugin_wire::{HelloPlugin, PLUGIN_PROTOCOL, PLUGIN_WIRE_V};
    use serde_json::json;

    fn expect(bundled: bool) -> Expect {
        Expect {
            bundled,
            plugin: false,
            helper: false,
            self_sandbox: None,
            unconfined_ok: false,
            host_minor: 0,
        }
    }

    fn hello(minor: u32, envelope: Option<&str>) -> Hello {
        Hello {
            v: 1,
            minor,
            role: HelloRole::Worker,
            family: "test".into(),
            kinds: vec![KindVersion::new("test.echo", 1)],
            warm: false,
            envelope: envelope.map(str::to_owned),
            self_sandbox: None,
            pid: 1,
            kind: None,
            id: None,
            plugin: None,
        }
    }

    fn plugin_hello(protocol: Option<&str>) -> Vec<u8> {
        let mut h = hello(0, None);
        h.family = "plugin".into();
        h.plugin = protocol.map(|p| HelloPlugin { protocol: p.into() });
        line(1, &WorkerMsg::Hello(h))
    }

    fn plugin_expect() -> Expect {
        Expect {
            plugin: true,
            ..expect(false)
        }
    }

    fn refused(plugin: &str) -> Frame {
        Frame::Fail(ExitReason::PluginProtocol {
            host: PLUGIN_PROTOCOL.into(),
            plugin: plugin.into(),
        })
    }

    fn line(seq: u64, msg: &WorkerMsg) -> Vec<u8> {
        codec::encode(seq, msg).unwrap()
    }

    #[test]
    fn hello_first_then_messages_of_the_started_job() {
        let mut f = Framing::new(expect(true));
        let h = WorkerMsg::Hello(hello(0, Some(fin_jobs::envelope_id())));
        assert!(matches!(f.line(&line(1, &h), None), Frame::Hello(_)));
        assert_eq!(f.line(&line(2, &WorkerMsg::Alive {}), None), Frame::Alive);
        let r = WorkerMsg::Result {
            job: "j1".into(),
            value: json!(1),
        };
        assert_eq!(f.line(&line(3, &r), Some("j1")), Frame::Msg(r.clone()));
        assert_eq!(f.line(&line(4, &r), Some("j2")), protocol("otherJob"));
    }

    #[test]
    fn order_seq_and_second_hello_are_errors() {
        let mut f = Framing::new(expect(true));
        assert_eq!(
            f.line(&line(1, &WorkerMsg::Alive {}), None),
            protocol("order")
        );
        let mut f = Framing::new(expect(true));
        let h = WorkerMsg::Hello(hello(0, Some(fin_jobs::envelope_id())));
        f.line(&line(1, &h), None);
        assert_eq!(
            f.line(&line(3, &WorkerMsg::Alive {}), None),
            protocol("seq")
        );
        let mut f = Framing::new(expect(true));
        f.line(&line(1, &h), None);
        assert_eq!(f.line(&line(2, &h), None), protocol("hello"));
    }

    #[test]
    fn bundled_needs_the_envelope_and_plugins_do_not() {
        let mut f = Framing::new(expect(true));
        let h = WorkerMsg::Hello(hello(0, Some("0000000000000000")));
        assert!(matches!(
            f.line(&line(1, &h), None),
            Frame::Fail(ExitReason::ProtocolMismatch { .. })
        ));
        let mut f = Framing::new(expect(false));
        let h = WorkerMsg::Hello(hello(1, None));
        assert!(matches!(f.line(&line(1, &h), None), Frame::Hello(_)));
        let unknown = br#"{"v":1,"t":"future","seq":2,"id":7}"#;
        assert_eq!(f.line(unknown, None), Frame::ReplyUnknown(7));
        let unknown = br#"{"v":1,"t":"future","seq":3}"#;
        assert_eq!(f.line(unknown, None), Frame::DropUnknown);
        assert_eq!(f.dropped, 1);
    }

    #[test]
    fn unknown_type_at_the_hosts_minor_is_an_error() {
        let mut f = Framing::new(expect(false));
        f.line(&line(1, &WorkerMsg::Hello(hello(0, None))), None);
        let unknown = br#"{"v":1,"t":"future","seq":2,"id":7}"#;
        assert_eq!(f.line(unknown, None), protocol("unknownType"));
    }

    #[test]
    fn self_sandbox_and_role_must_match() {
        let mut f = Framing::new(Expect {
            self_sandbox: Some("worker".into()),
            ..expect(true)
        });
        let h = WorkerMsg::Hello(hello(0, Some(fin_jobs::envelope_id())));
        assert_eq!(f.line(&line(1, &h), None), protocol("selfSandbox"));
        // `none`: requested, nothing applied (F2). Unrequested, `none` is still a mismatch.
        let mut hh = hello(0, Some(fin_jobs::envelope_id()));
        hh.self_sandbox = Some(fin_jobs::sandbox::NONE.into());
        let none = WorkerMsg::Hello(hh);
        let mut f = Framing::new(Expect {
            self_sandbox: Some("worker".into()),
            unconfined_ok: true,
            ..expect(true)
        });
        assert!(matches!(f.line(&line(1, &none), None), Frame::Hello(_)));
        // A host whose own mechanism is not disabled never takes `none` (review of Task 3, B1).
        let mut f = Framing::new(Expect {
            self_sandbox: Some("worker".into()),
            ..expect(true)
        });
        assert_eq!(f.line(&line(1, &none), None), protocol("selfSandbox"));
        let mut f = Framing::new(expect(true));
        assert_eq!(f.line(&line(1, &none), None), protocol("selfSandbox"));
        let mut f = Framing::new(Expect {
            helper: true,
            ..expect(true)
        });
        assert_eq!(f.line(&line(1, &h), None), protocol("role"));
    }

    #[test]
    fn a_plugin_without_the_protocol_field_is_prerelease() {
        let mut f = Framing::new(plugin_expect());
        assert_eq!(f.line(&plugin_hello(None), None), refused("prerelease"));
        // `plugin` present, `protocol` absent: the same.
        let raw = br#"{"v":1,"t":"hello","seq":1,"minor":0,"role":"worker","family":"plugin","pid":1,"plugin":{}}"#;
        let mut f = Framing::new(plugin_expect());
        assert_eq!(f.line(raw, None), refused("prerelease"));
    }

    #[test]
    fn another_plugin_major_is_refused_before_the_typed_decode() {
        let mut f = Framing::new(plugin_expect());
        assert_eq!(f.line(&plugin_hello(Some("2.0")), None), refused("2.0"));
        // A major-2 hello that today's `Hello` cannot decode (no role, another `v`).
        let raw = br#"{"v":2,"t":"hello","seq":1,"plugin":{"protocol":"2.1"},"shape":"new"}"#;
        let mut f = Framing::new(plugin_expect());
        assert_eq!(f.line(raw, None), refused("2.1"));
        // Not `major.minor` at all.
        let mut f = Framing::new(plugin_expect());
        assert_eq!(f.line(&plugin_hello(Some("one")), None), refused("one"));
        let raw = br#"{"v":1,"t":"hello","seq":1,"plugin":{"protocol":7}}"#;
        let mut f = Framing::new(plugin_expect());
        assert_eq!(f.line(raw, None), refused("7"));
    }

    #[test]
    fn a_newer_plugin_minor_is_lenient_and_the_same_minor_is_not() {
        let mut f = Framing::new(plugin_expect());
        assert!(matches!(
            f.line(&plugin_hello(Some("1.4")), None),
            Frame::Hello(_)
        ));
        let unknown = br#"{"v":1,"t":"future","seq":2,"id":7}"#;
        assert_eq!(f.line(unknown, None), Frame::ReplyUnknown(7));
        let mut f = Framing::new(plugin_expect());
        assert!(matches!(
            f.line(&plugin_hello(Some(PLUGIN_PROTOCOL)), None),
            Frame::Hello(_)
        ));
        let unknown = br#"{"v":1,"t":"future","seq":2,"id":7}"#;
        assert_eq!(f.line(unknown, None), protocol("unknownType"));
        // The envelope minor of a plugin hello does not make it lenient: it is frozen.
        let mut h = hello(3, None);
        h.plugin = Some(HelloPlugin {
            protocol: PLUGIN_PROTOCOL.into(),
        });
        let mut f = Framing::new(plugin_expect());
        assert!(matches!(
            f.line(&line(1, &WorkerMsg::Hello(h)), None),
            Frame::Hello(_)
        ));
        assert_eq!(f.line(unknown, None), protocol("unknownType"));
    }

    #[test]
    fn a_plugin_hello_v_is_the_frozen_wire_v() {
        let mut h = hello(0, None);
        h.v = PLUGIN_WIRE_V + 1;
        h.plugin = Some(HelloPlugin {
            protocol: PLUGIN_PROTOCOL.into(),
        });
        let mut f = Framing::new(plugin_expect());
        assert_eq!(
            f.line(&line(1, &WorkerMsg::Hello(h)), None),
            Frame::Fail(ExitReason::ProtocolMismatch {
                expected: format!("v{PLUGIN_WIRE_V}"),
                got: format!("v{}", PLUGIN_WIRE_V + 1),
            })
        );
    }

    #[test]
    fn a_worker_of_another_family_is_unaffected() {
        // No `plugin` field: accepted as before, bundled or not.
        let mut f = Framing::new(expect(false));
        assert!(matches!(
            f.line(&line(1, &WorkerMsg::Hello(hello(0, None))), None),
            Frame::Hello(_)
        ));
        let mut f = Framing::new(expect(true));
        let h = WorkerMsg::Hello(hello(0, Some(fin_jobs::envelope_id())));
        assert!(matches!(f.line(&line(1, &h), None), Frame::Hello(_)));
        // A `plugin` field of another major is not read.
        let mut f = Framing::new(expect(false));
        assert!(matches!(
            f.line(&plugin_hello(Some("2.0")), None),
            Frame::Hello(_)
        ));
    }
}

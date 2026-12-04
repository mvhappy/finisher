//! Process handshake (`hello`), post-job settle (`ready`/exit), and warm `shutdown` helpers
//! for [`FakeHost`].

use std::time::{Duration, Instant};

use fin_jobs::plugin_wire::{
    PLUGIN_PROTOCOL, PLUGIN_PROTOCOL_MAJOR, PLUGIN_WIRE_V, parse_protocol,
};
use fin_jobs::{Hello, HostMsg, KindVersion, Role, WorkerMsg};
use fin_plugin_api::protocol::{COMMAND_KIND, COMMAND_KIND_VERSION};

use super::{FakeHost, HELLO_WAIT, SETTLE_WAIT};
use crate::process::{Event, PluginProcess, Sent, Step};

impl FakeHost<'_> {
    /// The process's `hello`, checked as the job host checks a `plugin` process (arch D46):
    /// plugin protocol 1.x (`hello.plugin.protocol`; none is a pre-release plugin), envelope `v`
    /// [`PLUGIN_WIRE_V`], a worker of the `plugin` family serving `plugin.command` v1, warm
    /// exactly when started warm. `Err((code, message))` otherwise.
    pub fn hello(p: &mut PluginProcess) -> Result<Hello, (&'static str, String)> {
        let deadline = p.now() + HELLO_WAIT;
        Self::hello_by(p, deadline, HELLO_WAIT)
    }

    /// [`FakeHost::hello`] bounded by an absolute `deadline` (reporting `limit` in timeout text):
    /// a `hello` stamped by it counts however late it is consumed; with none by then, the
    /// leader's sampled exit is a crash and a running leader a timeout.
    pub fn hello_by(
        p: &mut PluginProcess,
        deadline: Instant,
        limit: Duration,
    ) -> Result<Hello, (&'static str, String)> {
        let crashed = |when: &str, code: Option<i32>| {
            Err((
                "PLUGIN_CRASHED",
                format!("the process exited {when} (exit {code:?})"),
            ))
        };
        let h = match p.next_by(deadline) {
            Step::Event(Event::Msg(WorkerMsg::Hello(h)), _) => h,
            Step::Event(Event::Eof, _) => {
                // Its exit code if a poll sees it by the deadline (at most 1 s).
                let by = deadline.min(p.now() + Duration::from_secs(1));
                let code = p.wait_exit_by(by).and_then(|s| s.code);
                return crashed("before hello", code);
            }
            Step::Cutoff { exit: Some(e), .. } => {
                return crashed("and sent no hello by the deadline", e.code);
            }
            Step::Cutoff { exit: None, .. } => {
                return Err((
                    "PLUGIN_TIMEOUT",
                    format!("no hello within {} s", limit.as_secs()),
                ));
            }
            Step::Event(other, _) => {
                return Err(("PLUGIN_PROTOCOL", format!("hello first, got {other:?}")));
            }
        };
        let kind = KindVersion::new(COMMAND_KIND, COMMAND_KIND_VERSION);
        let protocol = h.plugin.as_ref().map(|p| p.protocol.as_str());
        let problem = if protocol
            .and_then(parse_protocol)
            .is_none_or(|(major, _)| major != PLUGIN_PROTOCOL_MAJOR)
        {
            Some(format!(
                "the plugin speaks plugin protocol {}, the host {PLUGIN_PROTOCOL}",
                protocol.unwrap_or("prerelease")
            ))
        } else if h.v != PLUGIN_WIRE_V {
            Some(format!("hello names protocol {}", h.v))
        } else if h.role != Role::Worker || h.family != "plugin" {
            Some(format!(
                "hello names role {:?}, family {:?}",
                h.role, h.family
            ))
        } else if !h.kinds.contains(&kind) {
            Some(format!(
                "hello does not name {COMMAND_KIND} v{COMMAND_KIND_VERSION}"
            ))
        } else if p.warm && !h.warm {
            // A cold process's `warm` is not read (`jobs/attempt.ts`).
            Some(format!(
                "hello says warm: {} for a process started warm: {}",
                h.warm, p.warm
            ))
        } else {
            None
        };
        match problem {
            Some(m) => Err(("PLUGIN_PROTOCOL", m)),
            None => {
                p.hello_kinds = h.kinds.clone();
                Ok(h)
            }
        }
    }

    /// After a job's end: a warm process sends `ready` (stamped within [`SETTLE_WAIT`]), a cold
    /// one exits 0 (seen by a poll by then, the one made after the limit included).
    pub fn settle(p: &mut PluginProcess) -> Result<(), String> {
        let limit = p.now() + SETTLE_WAIT;
        let s = SETTLE_WAIT.as_secs();
        if p.warm {
            return match p.next_by(limit) {
                Step::Event(Event::Msg(WorkerMsg::Ready {}), _) => Ok(()),
                Step::Event(Event::Unknown(t), _) => {
                    Err(format!("a {t} message in place of ready"))
                }
                Step::Event(e, _) => Err(format!("{e:?} in place of ready")),
                Step::Cutoff { exit: Some(e), .. } => Err(format!(
                    "the process exited {:?} with no ready within {s} s of the job's end",
                    e.code
                )),
                Step::Cutoff { exit: None, .. } => {
                    Err(format!("no ready within {s} s of the job's end"))
                }
            };
        }
        match p.wait_exit_by(limit) {
            Some(e) if e.success() => Ok(()),
            Some(e) => Err(format!(
                "the cold process exited {:?} after its job",
                e.code
            )),
            None => Err(format!("the cold process still runs {s} s after its job")),
        }
    }

    /// Ends a warm process as the host does (`shutdown`); whether it exited 0 in time.
    pub fn shutdown(p: &mut PluginProcess) -> Result<(), String> {
        let until = p.now() + SETTLE_WAIT;
        if p.send_by(&HostMsg::Shutdown {}, until) == Sent::TimedOut {
            p.kill();
            return Err(format!(
                "stdin stayed blocked for {} s on shutdown",
                SETTLE_WAIT.as_secs()
            ));
        }
        match p.wait_exit_by(until) {
            Some(e) if e.success() => Ok(()),
            Some(e) => Err(format!("the process exited {:?} on shutdown", e.code)),
            None => {
                p.kill();
                Err(format!(
                    "the process still ran {} s after shutdown",
                    SETTLE_WAIT.as_secs()
                ))
            }
        }
    }
}

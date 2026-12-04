//! Process handshake (`hello`), post-job settle (`ready`/exit), and warm `shutdown` helpers
//! for [`FakeHost`].

use std::time::{Duration, Instant};

use fin_jobs::plugin_wire::{
    PLUGIN_PROTOCOL, PLUGIN_PROTOCOL_MAJOR, PLUGIN_WIRE_V, parse_protocol,
};
use fin_jobs::{Hello, HostMsg, KindVersion, Role, WorkerMsg};
use fin_plugin_api::protocol::{COMMAND_KIND, COMMAND_KIND_VERSION};

use super::{FakeHost, HELLO_WAIT, SETTLE_WAIT};
use crate::process::{Event, PluginProcess, Sent};

impl FakeHost<'_> {
    /// The process's `hello`, checked as the job host checks a `plugin` process (arch D46):
    /// plugin protocol 1.x (`hello.plugin.protocol`; none is a pre-release plugin), envelope `v`
    /// [`PLUGIN_WIRE_V`], a worker of the `plugin` family serving `plugin.command` v1, warm
    /// exactly when started warm. `Err((code, message))` otherwise.
    pub fn hello(p: &mut PluginProcess) -> Result<Hello, (&'static str, String)> {
        Self::hello_by(p, Instant::now() + HELLO_WAIT, HELLO_WAIT)
    }

    /// [`FakeHost::hello`] bounded by an absolute `deadline` (reporting `limit` in timeout text).
    pub fn hello_by(
        p: &mut PluginProcess,
        deadline: Instant,
        limit: Duration,
    ) -> Result<Hello, (&'static str, String)> {
        let h = match p.recv(deadline) {
            Some(Event::Msg(WorkerMsg::Hello(h))) => h,
            // `Exited` is provisional, but `hello`'s deadline is its limit: a process that has
            // exited and sent no `hello` by then has crashed whatever it still has queued.
            Some(e @ (Event::Eof | Event::Exited)) => {
                // Its exit code if it comes by the deadline (at most 1 s): never past it.
                let by = deadline.min(Instant::now() + Duration::from_secs(1));
                let code = p.wait_exit_by(by).and_then(|s| s.code());
                let when = if e == Event::Eof {
                    "before hello"
                } else {
                    "and sent no hello by the deadline"
                };
                return Err((
                    "PLUGIN_CRASHED",
                    format!("the process exited {when} (exit {code:?})"),
                ));
            }
            None => {
                return Err((
                    "PLUGIN_TIMEOUT",
                    format!("no hello within {} s", limit.as_secs()),
                ));
            }
            Some(other) => return Err(("PLUGIN_PROTOCOL", format!("hello first, got {other:?}"))),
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

    /// After a job's end: a warm process sends `ready`, a cold one exits 0.
    pub fn settle(p: &mut PluginProcess) -> Result<(), String> {
        if p.warm {
            return match p.recv(Instant::now() + SETTLE_WAIT) {
                Some(Event::Msg(WorkerMsg::Ready {})) => Ok(()),
                Some(Event::Unknown(t)) => Err(format!("a {t} message in place of ready")),
                // The settle deadline is its limit: an exit with no `ready` by then.
                Some(Event::Exited) => Err(format!(
                    "the process exited with no ready within {} s of the job's end",
                    SETTLE_WAIT.as_secs()
                )),
                Some(e) => Err(format!("{e:?} in place of ready")),
                None => Err(format!(
                    "no ready within {} s of the job's end",
                    SETTLE_WAIT.as_secs()
                )),
            };
        }
        match p.wait_exit(SETTLE_WAIT) {
            Some(s) if s.success() => Ok(()),
            Some(s) => Err(format!(
                "the cold process exited {:?} after its job",
                s.code()
            )),
            None => Err(format!(
                "the cold process still runs {} s after its job",
                SETTLE_WAIT.as_secs()
            )),
        }
    }

    /// Ends a warm process as the host does (`shutdown`); whether it exited 0 in time.
    pub fn shutdown(p: &mut PluginProcess) -> Result<(), String> {
        let until = Instant::now() + SETTLE_WAIT;
        if p.send_by(&HostMsg::Shutdown {}, until) == Sent::TimedOut {
            p.kill();
            return Err(format!(
                "stdin stayed blocked for {} s on shutdown",
                SETTLE_WAIT.as_secs()
            ));
        }
        match p.wait_exit_by(until) {
            Some(s) if s.success() => Ok(()),
            Some(s) => Err(format!("the process exited {:?} on shutdown", s.code())),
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

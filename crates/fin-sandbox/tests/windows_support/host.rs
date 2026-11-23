//! A job host for the escape suite (#442; plan 7C Task 18): worker and plugin probes start
//! through `fin_jobhost::Host` with the suite's `SandboxSpawner`, as `fin-node` builds it, so a
//! case exercises the host's own placement (suspended spawn, security-capabilities attribute,
//! private desktop, process DACL, the host, group and leaf Jobs), not a copy of it.
//!
//! The probe never says hello: `hello_ms` outlasts the slowest op (a connect that times out),
//! and it writes its JSON to `FIN_PROBE_OUT` and nothing to stdout (the host reads a stdout line
//! that is not a hello as a protocol error). The test hook records each process's Job
//! membership while it is still suspended.

use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_jobhost::spawner::{Qos, SpawnRequest, Spawner};
use fin_jobhost::{
    EventSink, ExitInfo, GroupSpec, Host, HostEvent, HostOptions, SuspendedProbe, Timing,
};

const WAIT: Duration = Duration::from_secs(180);

pub struct ProbeHost {
    host: Host,
    rx: Receiver<HostEvent>,
    placed: Arc<Mutex<Vec<SuspendedProbe>>>,
}

/// How one probe run ended.
#[derive(Debug)]
pub struct Ran {
    pub exit: ExitInfo,
    /// `IsProcessInJob` for the host, group and leaf Jobs while it was suspended.
    pub placed: SuspendedProbe,
    pub stderr: Vec<String>,
}

impl ProbeHost {
    pub fn new(spawner: Arc<dyn Spawner>, binary_dir: &std::path::Path) -> ProbeHost {
        let mut opts = HostOptions::new(binary_dir);
        opts.spawner = spawner;
        opts.timing = Timing {
            hello_ms: 120_000,
            hung_ms: 120_000,
            kill_wait_ms: 3_000,
            rss_sample_ms: 1_000,
            exit_drain_ms: 200,
        };
        opts.watchdog = false;
        let placed = Arc::new(Mutex::new(Vec::new()));
        let seen = placed.clone();
        opts.suspended_hook_for_test = Some(Arc::new(move |p: &SuspendedProbe| {
            seen.lock().unwrap().push(*p);
            Ok(())
        }));
        let (sink, rx) = EventSink::channel(4096);
        let host = Host::start(opts, sink).expect("the job host starts");
        ProbeHost { host, rx, placed }
    }

    /// Spawns `req` in a group of its own and waits for its exit.
    pub fn run(&self, req: SpawnRequest) -> Ran {
        let group = self.host.open_group(GroupSpec {
            label: "escape".into(),
            memory_bytes: None,
            qos: Qos::Normal,
        });
        let (tx, spawned) = mpsc::channel();
        self.host.spawn(
            group,
            req,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        let proc = spawned
            .recv_timeout(WAIT)
            .expect("the spawn answers")
            .expect("the job host spawns the probe");
        let until = Instant::now() + WAIT;
        let mut stderr = Vec::new();
        let exit = loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left).expect("the probe exits") {
                HostEvent::Exit { proc: p, info } if p == proc => break info,
                HostEvent::Stderr { proc: p, line } if p == proc => stderr.push(line),
                _ => {}
            }
        };
        self.host.close_group(group);
        let placed = self
            .placed
            .lock()
            .unwrap()
            .pop()
            .expect("the suspended hook saw the probe");
        Ran {
            exit,
            placed,
            stderr,
        }
    }
}

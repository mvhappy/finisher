//! A process's stdin: a bounded queue (256 messages or 4 MiB, Decision 11) drained by its own
//! thread. Enqueueing never blocks; a full queue means the process is not reading. A `plugin`
//! process's `start` is written as plugin protocol 1.0's `PluginStart` (arch D46): no
//! directories, helpers or host paths; an `attach` to one is a refused send.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex};

use fin_jobs::HostMsg;
use fin_jobs::codec;
use fin_jobs::plugin_wire::{self, PluginStart};

use crate::SendError;

pub(crate) const MAX_MESSAGES: usize = 256;
pub(crate) const MAX_BYTES: usize = 4 << 20;

#[derive(Default)]
struct Queue {
    lines: VecDeque<Vec<u8>>,
    bytes: usize,
    seq: u64,
    /// `close_stdin`: the pipe closes once the queue is written.
    closing: bool,
    /// The pipe is gone (the process exited or closed its stdin).
    dead: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Writer {
    q: Arc<(Mutex<Queue>, Condvar)>,
    /// The process's spawn family is `plugin`.
    plugin: bool,
}

impl Writer {
    /// A process's writer; `plugin` for a process of the `plugin` family.
    pub fn new(plugin: bool) -> Writer {
        Writer {
            q: Arc::default(),
            plugin,
        }
    }

    /// Frames `msg` with the next `seq` and enqueues it. A plugin's `start` is projected first;
    /// one a plugin cannot take (a file outside `in/` and `out/`) is `Encode`, nothing queued.
    /// A plugin process takes plugin protocol 1.0's host messages only (`start`, `cancel`,
    /// `reply`, `shutdown`): any other (`attach`, a helper's; `promote`, a bundled process's) is
    /// `Encode` too.
    pub fn send(&self, msg: &HostMsg) -> Result<(), SendError> {
        let projected = match msg {
            HostMsg::Start(s) if self.plugin => {
                Some(PluginStart::project(s).map_err(|e| SendError::Encode(e.to_string()))?)
            }
            HostMsg::Attach(_) | HostMsg::Promote {} if self.plugin => {
                return Err(SendError::Encode(format!(
                    "a plugin process takes no `{}` (plugin protocol 1.0)",
                    msg.type_name()
                )));
            }
            HostMsg::Start(_)
            | HostMsg::Attach(_)
            | HostMsg::Cancel { .. }
            | HostMsg::Reply { .. }
            | HostMsg::Promote {}
            | HostMsg::Shutdown {} => None,
        };
        let (lock, cv) = &*self.q;
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        if q.dead || q.closing {
            return Err(SendError::Gone);
        }
        let line = match &projected {
            Some(p) => plugin_wire::encode_start(q.seq + 1, p),
            None => codec::encode(q.seq + 1, msg),
        }
        .map_err(|e| SendError::Encode(e.to_string()))?;
        if q.lines.len() >= MAX_MESSAGES || q.bytes + line.len() > MAX_BYTES {
            return Err(SendError::QueueFull);
        }
        q.seq += 1;
        q.bytes += line.len();
        q.lines.push_back(line);
        cv.notify_one();
        Ok(())
    }

    /// Closes the pipe once what is queued has been written.
    pub fn close(&self) {
        let (lock, cv) = &*self.q;
        lock.lock().unwrap_or_else(|e| e.into_inner()).closing = true;
        cv.notify_one();
    }

    /// The process is gone: drop the queue and stop.
    pub fn kill(&self) {
        let (lock, cv) = &*self.q;
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        q.dead = true;
        q.lines.clear();
        q.bytes = 0;
        cv.notify_one();
    }

    /// The writer thread's loop: writes lines until closed, killed or the pipe breaks.
    pub fn run(&self, mut pipe: impl Write) {
        let (lock, cv) = &*self.q;
        loop {
            let line = {
                let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if q.dead {
                        return;
                    }
                    if let Some(line) = q.lines.pop_front() {
                        q.bytes -= line.len();
                        break line;
                    }
                    if q.closing {
                        return;
                    }
                    q = cv.wait(q).unwrap_or_else(|e| e.into_inner());
                }
            };
            // `write_all` retries `Interrupted`.
            if pipe.write_all(&line).and_then(|()| pipe.flush()).is_err() {
                self.kill();
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_is_bounded_by_count_and_bytes() {
        let w = Writer::default();
        for _ in 0..MAX_MESSAGES {
            w.send(&HostMsg::Shutdown {}).unwrap();
        }
        assert_eq!(w.send(&HostMsg::Shutdown {}), Err(SendError::QueueFull));
        let w = Writer::default();
        let big = HostMsg::Reply {
            id: 1,
            value: Some(serde_json::Value::String("x".repeat(1 << 20))),
            error: None,
        };
        assert!(matches!(w.send(&big), Err(SendError::Encode(_))));
        let mid = HostMsg::Reply {
            id: 1,
            value: Some(serde_json::Value::String("x".repeat(900 << 10))),
            error: None,
        };
        for _ in 0..4 {
            w.send(&mid).unwrap();
        }
        assert_eq!(w.send(&mid), Err(SendError::QueueFull));
    }

    #[test]
    fn lines_are_written_in_order_with_seq_and_close_ends() {
        let w = Writer::default();
        w.send(&HostMsg::Shutdown {}).unwrap();
        w.send(&HostMsg::Shutdown {}).unwrap();
        w.close();
        assert_eq!(w.send(&HostMsg::Shutdown {}), Err(SendError::Gone));
        let mut out = Vec::new();
        w.run(&mut out);
        let text = String::from_utf8(out).unwrap();
        let seqs: Vec<u64> = text
            .lines()
            .map(|l| {
                serde_json::from_str::<serde_json::Value>(l).unwrap()["seq"]
                    .as_u64()
                    .unwrap()
            })
            .collect();
        assert_eq!(seqs, [1, 2]);
    }

    fn start(files: Vec<fin_jobs::FileGrant>) -> HostMsg {
        HostMsg::Start(fin_jobs::Start {
            job: fin_jobs::StartJob {
                id: "j1".into(),
                kind: "analyze".into(),
                kind_version: 1,
                params: serde_json::json!({}),
                checkpoint: None,
                attempt: 1,
                extra: Some(serde_json::json!({ "locale": "en" })),
            },
            limits: fin_jobs::Limits::default(),
            files,
            helpers: vec![],
            dirs: fin_jobs::Dirs {
                job: "/srv/fin/jobs/j1".into(),
                tmp: "/srv/fin/jobs/j1/tmp".into(),
            },
            diagnostics: true,
        })
    }

    fn grant(name: &str) -> fin_jobs::FileGrant {
        fin_jobs::FileGrant {
            name: name.into(),
            path: format!("/srv/fin/jobs/j1/{name}").into(),
            mode: fin_jobs::FileMode::Read,
            bytes: Some(8),
        }
    }

    fn written(w: &Writer) -> String {
        w.close();
        let mut out = Vec::new();
        w.run(&mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_plugin_process_gets_the_projected_start_with_no_host_path() {
        let w = Writer::new(true);
        w.send(&start(vec![grant("in/pcm.raw"), grant("out/a.json")]))
            .unwrap();
        w.send(&HostMsg::Shutdown {}).unwrap();
        let text = written(&w);
        let first = text.lines().next().unwrap();
        assert!(
            !first.contains("dirs") && !first.contains("helpers"),
            "{first}"
        );
        assert!(!first.contains("/srv/"), "no absolute path: {first}");
        let v: serde_json::Value = serde_json::from_str(first).unwrap();
        assert_eq!(v["t"], "start");
        assert_eq!(v["files"][0]["handle"], "in");
        assert_eq!(v["files"][0]["path"], "pcm.raw");
        assert_eq!(v["job"]["extra"]["locale"], "en", "extra stays opaque");
        assert!(text.lines().nth(1).unwrap().contains(r#""seq":2"#));
    }

    #[test]
    fn a_start_a_plugin_cannot_take_fails_the_send() {
        let w = Writer::new(true);
        assert!(matches!(
            w.send(&start(vec![grant("frame.bin")])),
            Err(SendError::Encode(e)) if e.contains("frame.bin")
        ));
        // Nothing was queued and no `seq` used.
        w.send(&HostMsg::Shutdown {}).unwrap();
        let text = written(&w);
        assert_eq!(text.lines().count(), 1);
        assert!(text.contains(r#""seq":1"#));
    }

    #[test]
    fn a_plugin_process_gets_only_the_plugin_protocol_messages() {
        let attach = HostMsg::Attach(fin_jobs::Attach {
            job: "j1".into(),
            files: vec![grant("in/pcm.raw")],
            dirs: fin_jobs::Dirs {
                job: "/srv/fin/jobs/j1".into(),
                tmp: "/srv/fin/jobs/j1/tmp".into(),
            },
        });
        let w = Writer::new(true);
        assert!(matches!(
            w.send(&attach),
            Err(SendError::Encode(e)) if e.contains("attach")
        ));
        // `start`, `cancel`, `reply` and `shutdown` go; nothing of the refused one, no `seq`.
        w.send(&start(vec![grant("in/pcm.raw")])).unwrap();
        w.send(&HostMsg::Cancel {
            job: "j1".into(),
            reason: fin_jobs::CancelReason::Cancel,
        })
        .unwrap();
        w.send(&HostMsg::Reply {
            id: 1,
            value: Some(serde_json::json!(1)),
            error: None,
        })
        .unwrap();
        w.send(&HostMsg::Shutdown {}).unwrap();
        let text = written(&w);
        let types: Vec<String> = text
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["t"].to_string())
            .collect();
        assert_eq!(
            types,
            [r#""start""#, r#""cancel""#, r#""reply""#, r#""shutdown""#]
        );
        assert!(text.lines().next().unwrap().contains(r#""seq":1"#));
        // Another process takes `attach` (a helper's).
        assert!(Writer::default().send(&attach).is_ok());
    }

    #[test]
    fn other_processes_get_the_envelope_start() {
        let w = Writer::default();
        w.send(&start(vec![grant("frame.bin")])).unwrap();
        let text = written(&w);
        assert!(text.contains(r#""dirs""#) && text.contains("/srv/fin/jobs/j1"));
    }
}

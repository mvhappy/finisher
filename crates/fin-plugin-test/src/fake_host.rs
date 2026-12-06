//! The fake host: starts plugin processes, checks their `hello`, runs `plugin.command` v1 jobs
//! as the real host does (the args checked against the schema before a job exists, a
//! [`PluginContext`] in `start.extra`, a [`CommandRun`] in `params` at the fixture's rev under
//! a held-snapshot handle) and `plugin.hook` v1 jobs (a [`HookRun`] in `params`), answers their
//! calls through [`Calls`], cancels, and records every call and every call that should not have
//! been made.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use fin_jobs::plugin_wire::PluginStart;
use fin_jobs::{
    Dirs, FileMode, HostMsg, JobError, Limits, PluginFile, Progress, Start, StartJob, WorkerMsg,
};

mod lifecycle;
use fin_plugin_api::Permission;
use fin_plugin_api::protocol::{
    ANALYZE_KIND, ANALYZE_KIND_VERSION, COMMAND_KIND, COMMAND_KIND_VERSION, CallLimits, CommandRun,
    FILE_KIND, FILE_KIND_VERSION, HOOK_KIND, HOOK_KIND_VERSION, HandleAccess, HandleInfo,
    HandleKind, HookRun, MAX_MESSAGE_BYTES, PluginContext, PluginHookRequest, PluginRefFull,
    UI_KIND, UI_KIND_VERSION, UiRender,
};
use fin_plugin_api::schema_subset::CompiledArgs;
use serde_json::{Value, json};

use crate::calls::{Calls, PAGE_BYTES};
use crate::plugin::Plugin;
use crate::process::{Event, PluginProcess, RunDirs, Sent, Step};
use crate::report::{CallRecord, Finding};
use crate::{HarnessError, report};

/// How long a process may take to say `hello` (a cold Node start on a slow runner).
pub const HELLO_WAIT: Duration = Duration::from_secs(15);
/// A cancel is honoured when the job ends within this (spec §7.4).
pub const CANCEL_LIMIT: Duration = Duration::from_secs(2);
/// A cancel run cancels at the first call, or this long after the start.
pub const CANCEL_AFTER: Duration = Duration::from_millis(200);
/// How long after a job's end a warm process has to send `ready`, a cold one to exit.
pub const SETTLE_WAIT: Duration = Duration::from_secs(2);

/// How a job ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ended {
    Result(Value),
    Error(JobError),
    /// No end within the command's timeout (it was then cancelled and given [`CANCEL_LIMIT`]).
    Timeout,
    /// The process's output closed before the job ended: its exit code, if it exited.
    Crashed(Option<i32>),
    /// A message that breaks the envelope or the job's protocol.
    Protocol(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobRun {
    pub ended: Ended,
    /// From the start to the verdict: the deciding event's stamp, or the deciding cutoff.
    pub ms: u64,
    /// A cancel run: from the cancel to the verdict, when the job ended.
    pub after_cancel_ms: Option<u64>,
    /// A cancel run whose job did not end within [`CANCEL_LIMIT`] of the cancel.
    pub cancel_ignored: bool,
    /// A cancel that could not be queued (stdin blocked to its limit, or the process gone): it
    /// set no limit, and the deadline governed.
    pub cancel_unsent: bool,
    /// A cancel was tried, queued or not (`cancel_unsent`); none is when `start` was never
    /// queued, or the job ended before its cancel checkpoint and deadline.
    pub cancel_tried: bool,
    /// Every `progress` message, with the milliseconds from the start to its stamp.
    pub progress: Vec<(u64, Progress)>,
}

/// What a job runs.
pub enum JobBody<'a> {
    /// A `plugin.command` v1 job. The command's schema: the host checks `args` with it before
    /// anything is sent.
    Command {
        schema: &'a CompiledArgs,
        args: Value,
    },
    /// A `plugin.hook` v1 job calling the handler [`Job::command`] names.
    Hook { request: PluginHookRequest },
    /// A cold `plugin.analyze` v1 job of the analyzer [`Job::command`] names: an `AnalyzeRun`,
    /// with `in/` (read) and `out/` (write) as the handles `in` and `out` ([`RunDirs::job`]).
    Analyze { run: Value },
    /// A warm `plugin.ui` v1 job rendering the surface [`Job::command`] names (8K Tasks 8 & 13).
    UiRender { render: UiRender },
    /// A cold `plugin.file` v1 job of the file command [`Job::command`] names: a `FileRun`, with
    /// `in/` and `out/` as for an analyzer.
    File { run: Value },
}

/// One command or hook job to run.
pub struct Job<'a> {
    /// The command's name, or the hook's handler (in the records and findings).
    pub command: &'a str,
    pub body: JobBody<'a>,
    /// When the job was submitted, if before now: the process it runs on was started for it
    /// (the real host counts a command's timeout from the submit, the process start included).
    pub submitted: Option<Instant>,
    pub timeout: Duration,
    /// `warm`, `cold` or `cancel` (in the records).
    pub phase: &'static str,
    /// Cancel it (at its first call or after [`CANCEL_AFTER`]).
    pub cancel: bool,
}

pub struct FakeHost<'a> {
    plugin: &'a Plugin,
    dirs: RunDirs,
    pub calls: Calls,
    pub records: Vec<CallRecord>,
    /// Calls that should not have been made, as findings.
    pub violations: Vec<Finding>,
    /// Every command `start` sent: (command, args).
    pub sent: Vec<(String, Value)>,
    next_job: u64,
}

/// `g` without its egress: a `net` grant with no origin, a `secrets` grant with no name.
fn without_egress(g: &Permission) -> Permission {
    match g {
        Permission::Net { .. } => Permission::Net {
            origins: Vec::new(),
        },
        Permission::Secrets { mode, .. } => Permission::Secrets {
            names: Vec::new(),
            mode: *mode,
        },
        other => other.clone(),
    }
}

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

impl<'a> FakeHost<'a> {
    pub fn new(plugin: &'a Plugin, dirs: RunDirs, calls: Calls) -> FakeHost<'a> {
        FakeHost {
            plugin,
            dirs,
            calls,
            records: Vec::new(),
            violations: Vec::new(),
            sent: Vec::new(),
            next_job: 0,
        }
    }

    pub fn dirs(&self) -> &RunDirs {
        &self.dirs
    }

    /// The job's context (`start.extra`): the manifest's permissions as the grants.
    pub fn context(&self, timeout_s: u16) -> PluginContext {
        let m = &self.plugin.manifest;
        PluginContext {
            host_api: fin_plugin_api::host_api(),
            plugin: PluginRefFull {
                id: m.id.clone(),
                version: m.version.clone(),
            },
            // A file command's import or export holds the grants the host gives it: every
            // origin and secret name stripped (`fileGrants`, plan 8L Decision 3).
            grants: if self.calls.no_egress {
                m.permissions.iter().map(without_egress).collect()
            } else {
                m.permissions.clone()
            },
            // Handles, not paths (arch D46); a cold job's `in`/`out` with [`RunDirs::job`]. The
            // roots reach the process in its environment (plan Task 7 part B).
            handles: self.handles(),
            locale: "en".into(),
            limits: CallLimits {
                timeout_s,
                message_bytes: MAX_MESSAGE_BYTES,
                page_bytes: PAGE_BYTES as u32,
            },
            runtimes: Default::default(),
            features: crate::calls::announced_features(),
        }
    }

    /// The handles a job may use: `pkg` and `tmp`, and `data` with `fs pluginData`.
    fn handles(&self) -> BTreeMap<String, HandleInfo> {
        let dir = |access| HandleInfo {
            kind: HandleKind::Dir,
            access,
        };
        let mut h = BTreeMap::from([
            ("pkg".to_owned(), dir(HandleAccess::Read)),
            ("tmp".to_owned(), dir(HandleAccess::ReadWrite)),
        ]);
        if let Some((_, writable)) = &self.dirs.data {
            let access = if *writable {
                HandleAccess::ReadWrite
            } else {
                HandleAccess::Read
            };
            h.insert("data".to_owned(), dir(access));
        }
        if self.dirs.job.is_some() {
            h.insert("in".to_owned(), dir(HandleAccess::Read));
            h.insert("out".to_owned(), dir(HandleAccess::ReadWrite));
        }
        h
    }

    /// The next processes' cold job directories (`None`: warm jobs only).
    pub fn set_job_dirs(&mut self, job: Option<crate::process::JobDirs>) {
        self.dirs.job = job;
    }

    pub fn spawn(&self, warm: bool) -> Result<PluginProcess, HarnessError> {
        PluginProcess::spawn(self.plugin, &self.dirs, warm)
    }

    /// Checks `args` against `schema` as the host does before a job exists:
    /// `PLUGIN_COMMAND_ARGS {problems}` and nothing sent when they do not pass.
    pub fn check_args(schema: &CompiledArgs, args: &Value) -> Result<(), JobError> {
        schema.validate(args).map_err(|problems| {
            JobError::new(
                "PLUGIN_COMMAND_ARGS",
                "the arguments do not match the command's schema",
            )
            .with_details(json!({ "problems": problems }))
        })
    }

    /// The plugin-facing `start` of a job (the projection the job host applies to the
    /// envelope's `start` for a `plugin` process: no directories, files by handle).
    fn start_msg(&self, id: &str, job: &Job<'_>) -> PluginStart {
        let snapshot = self.calls.snapshot();
        let (kind, kind_version, params) = match &job.body {
            JobBody::Command { args, .. } => {
                let run = CommandRun {
                    command: job.command.into(),
                    args: args.clone(),
                    project: snapshot.project.id.clone(),
                    branch: "main".into(),
                    rev: snapshot.rev,
                    snapshot: Some(format!("held-{id}")),
                    generation: None,
                    client_context: None,
                };
                let params = serde_json::to_value(run).expect("a command run serialises");
                (COMMAND_KIND, COMMAND_KIND_VERSION, params)
            }
            JobBody::Hook { request } => {
                let run = HookRun {
                    handler: job.command.into(),
                    request: request.clone(),
                };
                let params = serde_json::to_value(run).expect("a hook run serialises");
                (HOOK_KIND, HOOK_KIND_VERSION, params)
            }
            JobBody::Analyze { run } => (ANALYZE_KIND, ANALYZE_KIND_VERSION, run.clone()),
            JobBody::UiRender { render } => {
                let params = serde_json::to_value(render).expect("a ui render serialises");
                (UI_KIND, UI_KIND_VERSION, params)
            }
            JobBody::File { run } => (FILE_KIND, FILE_KIND_VERSION, run.clone()),
        };
        let timeout_s = u16::try_from(job.timeout.as_secs()).unwrap_or(u16::MAX);
        let start = Start {
            job: StartJob {
                id: id.into(),
                kind: kind.into(),
                kind_version,
                params,
                checkpoint: None,
                attempt: 1,
                extra: Some(
                    serde_json::to_value(self.context(timeout_s)).expect("a context serialises"),
                ),
            },
            limits: Limits::default(),
            files: vec![],
            helpers: vec![],
            dirs: Dirs {
                job: self.dirs.tmp.clone(),
                tmp: self.dirs.tmp.clone(),
            },
            diagnostics: false,
        };
        let mut msg = PluginStart::project(&start).expect("a start without files projects");
        if matches!(job.body, JobBody::Analyze { .. } | JobBody::File { .. }) {
            // As `cold.ts` grants them: the whole `in/` to read, the whole `out/` to write.
            let dir = |handle: &str, mode| PluginFile {
                name: format!("{handle}/"),
                handle: handle.into(),
                path: String::new(),
                mode,
                bytes: None,
            };
            msg.files = vec![dir("in", FileMode::Read), dir("out", FileMode::Write)];
        }
        msg
    }

    /// Sends the cancel, with the clock as it entered the writer queue (C) when it did.
    fn cancel_by(p: &mut PluginProcess, id: &str, deadline: Instant) -> (Sent, Instant) {
        p.send_queued_by(
            &HostMsg::Cancel {
                job: id.into(),
                reason: fin_jobs::CancelReason::Cancel,
            },
            deadline,
        )
    }

    fn record(&mut self, job: &Job<'_>, method: &str, code: Option<String>, after_cancel: bool) {
        self.records.push(CallRecord {
            command: job.command.into(),
            phase: job.phase,
            method: method.into(),
            code,
            after_cancel,
        });
    }

    /// Answers a call; a reply over one envelope line is answered `INTERNAL` instead (the
    /// host's `CallRouter#reply`).
    fn answer(
        &mut self,
        p: &mut PluginProcess,
        job: &Job<'_>,
        call: (u64, &str, &Value),
        after_cancel: bool,
        deadline: Instant,
    ) -> Sent {
        let (call_id, method, params) = call;
        let answer = self.calls.answer(method, params);
        let code = answer.reply.as_ref().err().map(|e| e.code.clone());
        self.record(job, method, code, after_cancel);
        if let (Some(v), Err(e)) = (&answer.violation, &answer.reply) {
            let (code, details) = v
                .finding
                .clone()
                .unwrap_or_else(|| (e.code.clone(), e.details.clone()));
            self.violations.push(report::Finding {
                check: v.check,
                code,
                command: Some(job.command.into()),
                phase: Some(job.phase),
                message: v.message.clone(),
                details,
            });
        }
        let (value, error) = match answer.reply {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e)),
        };
        let reply = HostMsg::Reply {
            id: call_id,
            value,
            error,
        };
        let sent = p.send_by(&reply, deadline);
        if sent == Sent::TooLarge {
            let e = JobError::new("INTERNAL", "the reply does not fit one envelope line")
                .with_details(json!({ "reason": "replyTooLarge" }));
            return p.send_by(
                &HostMsg::Reply {
                    id: call_id,
                    value: None,
                    error: Some(e),
                },
                deadline,
            );
        }
        sent
    }

    /// The process's output ended before the job did: its exit code if a poll sees the exit
    /// within a second.
    fn crashed(p: &mut PluginProcess) -> Ended {
        Ended::Crashed(p.wait_exit(Duration::from_secs(1)).and_then(|s| s.code))
    }

    /// The verdict at D for a job whose `start` was never queued (D passed first): settled for
    /// D, then the leader's exit sampled there (R4, R5). Output from before the job belongs to no
    /// job; only its end counts.
    fn expired(p: &mut PluginProcess, deadline: Instant) -> Ended {
        loop {
            match p.next_by(deadline) {
                Step::Cutoff { exit: Some(e), .. } => return Ended::Crashed(e.code),
                Step::Cutoff { exit: None, .. } => return Ended::Timeout,
                Step::Event(Event::Eof, _) => return Self::crashed(p),
                Step::Event(Event::Bad(e), _) => return Ended::Protocol(e),
                Step::Event(..) => {}
            }
        }
    }

    /// Runs one job on `p` to its end, by the verdict-timing rule ([`crate::process::Step`]):
    /// the first terminal event stamped within the current window is the verdict; with none at
    /// a cutoff, the leader's sampled exit makes it `PLUGIN_CRASHED`, and a running leader gets
    /// the cutoff's verdict: at the cancel checkpoint the cancel, at the deadline a sticky
    /// timeout (cancelled, then read on to the cancel's limit for cleanup only), at the cancel's
    /// limit an ignored cancel. A cancel never removes the deadline: once one is queued the
    /// deciding cutoff is the earlier of D and L.
    pub fn run(&mut self, p: &mut PluginProcess, job: &Job<'_>) -> JobRun {
        self.next_job += 1;
        let id = format!("j{}", self.next_job);
        let start = job.submitted.unwrap_or_else(|| p.now());
        let deadline = start + job.timeout;
        let done = |ended: Ended, at: Instant, cancelled: Option<Instant>| JobRun {
            ended,
            ms: ms(at.saturating_duration_since(start)),
            after_cancel_ms: cancelled.map(|c| ms(at.saturating_duration_since(c))),
            cancel_ignored: false,
            cancel_unsent: false,
            cancel_tried: false,
            progress: Vec::new(),
        };
        // Arguments outside the schema never reach the plugin.
        if let JobBody::Command { schema, args } = &job.body
            && let Err(e) = Self::check_args(schema, args)
        {
            self.calls.end_job();
            return done(Ended::Error(e), p.now(), None);
        }
        if p.now() > deadline {
            self.calls.end_job();
            return done(Self::expired(p, deadline), deadline, None);
        }
        self.calls.start_job(job.command, job.phase);
        self.calls.surface_job = matches!(job.body, JobBody::UiRender { .. });
        let msg = self.start_msg(&id, job);
        match p.send_start_by(&msg, deadline) {
            Sent::Ok => {
                if let JobBody::Command { args, .. } = &job.body {
                    self.sent.push((job.command.into(), args.clone()));
                }
            }
            Sent::Gone => {
                self.calls.end_job();
                let ended = Self::crashed(p);
                return done(ended, p.now(), None);
            }
            Sent::TooLarge => {
                self.calls.end_job();
                let e = JobError::new(
                    "PLUGIN_COMMAND_ARGS",
                    "the job does not fit one envelope line",
                );
                return done(Ended::Error(e), p.now(), None);
            }
            Sent::TimedOut => {
                self.calls.end_job();
                return done(Self::expired(p, deadline), deadline, None);
            }
        }
        let mut w = Window {
            deadline,
            checkpoint: job.cancel.then(|| p.now() + CANCEL_AFTER),
            cancelled: None,
            timed_out: false,
            cancel_unsent: false,
        };
        let mut progress = Vec::new();
        let mut cancel_ignored = false;
        let (result, at) = loop {
            let k = w.cutoff();
            let (e, at) = match p.next_by(k) {
                Step::Cutoff { at, exit: Some(e) } => break (Ended::Crashed(e.code), at),
                Step::Cutoff { at, exit: None } => {
                    if w.timed_out {
                        // The cleanup's end: the timeout stands.
                        break (Ended::Timeout, at);
                    }
                    if w.limit() == Some(k) {
                        // The cancel's limit, the leader running.
                        cancel_ignored = true;
                        break (Ended::Timeout, at);
                    }
                    if k == deadline {
                        // The deadline: a sticky timeout, cancelled (unless it already was)
                        // and read on to the cancel's limit for cleanup only.
                        w.timed_out = true;
                        if w.cancelled.is_none() {
                            w.cancel(p, &id);
                        }
                    } else {
                        // The cancel checkpoint.
                        w.cancel(p, &id);
                    }
                    continue;
                }
                Step::Event(e, at) => (e, at),
            };
            match e {
                Event::Msg(WorkerMsg::Call {
                    id: call,
                    method,
                    params,
                }) => {
                    if w.checkpoint.is_some() {
                        w.cancel(p, &id);
                    }
                    let after = w.cancelled.is_some();
                    // A reply that cannot be queued by the cutoff changes nothing: the cutoff
                    // decides.
                    let _ = self.answer(p, job, (call, &method, &params), after, w.cutoff());
                }
                Event::Msg(WorkerMsg::Result { job: j, value }) if j == id => {
                    break (Ended::Result(value), at);
                }
                Event::Msg(WorkerMsg::Error { job: j, error, .. }) if j == id => {
                    break (Ended::Error(error), at);
                }
                Event::Msg(WorkerMsg::Progress(m)) => {
                    progress.push((ms(at.saturating_duration_since(start)), m));
                }
                Event::Msg(WorkerMsg::Diag { .. } | WorkerMsg::Alive {}) | Event::Unknown(_) => {}
                Event::Msg(m) => {
                    let m = format!("a {} message during job {id}", m.type_name());
                    break (Ended::Protocol(m), at);
                }
                Event::Bad(e) => break (Ended::Protocol(e), at),
                Event::Eof => break (Self::crashed(p), at),
            }
        };
        self.calls.end_job();
        let mut run = if w.timed_out {
            done(Ended::Timeout, deadline, None)
        } else {
            let ended_cancel = (!matches!(result, Ended::Timeout))
                .then_some(w.cancelled)
                .flatten();
            done(result, at, ended_cancel)
        };
        run.cancel_ignored = cancel_ignored;
        run.cancel_unsent = w.cancel_unsent;
        run.cancel_tried = w.cancelled.is_some() || w.cancel_unsent;
        run.progress = progress;
        run
    }
}

/// A job's cutoffs.
struct Window {
    /// D: the submit plus the timeout. A cancel never removes it.
    deadline: Instant,
    /// The cancel checkpoint of a cancel run, until the cancel is tried.
    checkpoint: Option<Instant>,
    /// C: the host's clock as the cancel entered the writer queue; the cancel's limit L is C +
    /// [`CANCEL_LIMIT`]. `None` until a cancel is queued (one that could not be is no C).
    cancelled: Option<Instant>,
    /// The deadline passed with the leader running: the verdict is a timeout, whatever follows.
    timed_out: bool,
    /// A cancel could not be queued.
    cancel_unsent: bool,
}

impl Window {
    /// L, once a cancel is queued.
    fn limit(&self) -> Option<Instant> {
        self.cancelled.map(|c| c + CANCEL_LIMIT)
    }

    /// The deciding cutoff: the checkpoint (until the cancel is tried) or D, the earlier, and
    /// once a cancel is queued the earlier of that and L. After a timeout, L ends the cleanup
    /// (D, already past, when no cancel was queued).
    fn cutoff(&self) -> Instant {
        if self.timed_out {
            return self.limit().unwrap_or(self.deadline);
        }
        let k = self
            .checkpoint
            .map_or(self.deadline, |cp| cp.min(self.deadline));
        self.limit().map_or(k, |l| l.min(k))
    }

    /// Tries to queue the cancel (bounded by [`CANCEL_LIMIT`]); once queued, C is the clock the
    /// send path took as the writer queue accepted it, not on its return. One that cannot be
    /// queued sets no limit and is recorded: D still governs.
    fn cancel(&mut self, p: &mut PluginProcess, id: &str) {
        self.checkpoint = None;
        let bound = p.now() + CANCEL_LIMIT;
        match FakeHost::cancel_by(p, id, bound) {
            (Sent::Ok, c) => self.cancelled = Some(c),
            (Sent::Gone | Sent::TimedOut | Sent::TooLarge, _) => self.cancel_unsent = true,
        }
    }
}

#[cfg(test)]
mod seam_edges;
#[cfg(test)]
mod seam_tests;
#[cfg(test)]
mod tests;

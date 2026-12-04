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
use fin_plugin_api::protocol::{
    ANALYZE_KIND, ANALYZE_KIND_VERSION, COMMAND_KIND, COMMAND_KIND_VERSION, CallLimits, CommandRun,
    HOOK_KIND, HOOK_KIND_VERSION, HandleAccess, HandleInfo, HandleKind, HookRun, MAX_MESSAGE_BYTES,
    PluginContext, PluginHookRequest, PluginRefFull, UI_KIND, UI_KIND_VERSION, UiRender,
};
use fin_plugin_api::schema_subset::CompiledArgs;
use serde_json::{Value, json};

use crate::calls::{Calls, PAGE_BYTES};
use crate::plugin::Plugin;
use crate::process::{Event, PluginProcess, RunDirs, Sent};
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
    pub ms: u64,
    /// A cancel run: from the cancel to the job's end, when it ended.
    pub after_cancel_ms: Option<u64>,
    /// A cancel run whose job did not end within [`CANCEL_LIMIT`] of the cancel.
    pub cancel_ignored: bool,
    /// Every `progress` message, with the milliseconds from the start it arrived at.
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
            grants: m.permissions.clone(),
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
        if matches!(job.body, JobBody::Analyze { .. }) {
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

    fn cancel_by(p: &mut PluginProcess, id: &str, deadline: Instant) -> Sent {
        p.send_by(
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
        if let (Some((check, message)), Err(e)) = (&answer.violation, &answer.reply) {
            self.violations.push(report::Finding {
                check,
                code: e.code.clone(),
                command: Some(job.command.into()),
                phase: Some(job.phase),
                message: message.clone(),
                details: e.details.clone(),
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

    /// The process's output ended (or its exit was seen) before the job did: its exit code if
    /// it comes within a second.
    fn crashed(p: &mut PluginProcess) -> Ended {
        Ended::Crashed(p.wait_exit(Duration::from_secs(1)).and_then(|s| s.code()))
    }

    /// Whether the process's exit was seen before `limit`: it did not outlast the limit, even
    /// when reading its output to the end takes past it (a descendant holding the pipe).
    fn exited_before(p: &PluginProcess, limit: Instant) -> bool {
        p.exit_seen().is_some_and(|t| t < limit)
    }

    /// Runs one job on `p` to its end. Only a process still running at the job's deadline
    /// ends in [`Ended::Timeout`]; one whose exit was seen before it ends as its exit does.
    pub fn run(&mut self, p: &mut PluginProcess, job: &Job<'_>) -> JobRun {
        self.next_job += 1;
        let id = format!("j{}", self.next_job);
        let start = job.submitted.unwrap_or_else(Instant::now);
        let deadline = start + job.timeout;
        let done = |ended: Ended, cancelled: Option<Instant>| {
            let now = Instant::now();
            JobRun {
                ended,
                ms: ms(now - start),
                after_cancel_ms: cancelled.map(|c| ms(now - c)),
                cancel_ignored: false,
                progress: Vec::new(),
            }
        };
        let mut progress = Vec::new();
        // Arguments outside the schema never reach the plugin.
        if let JobBody::Command { schema, args } = &job.body
            && let Err(e) = Self::check_args(schema, args)
        {
            return done(Ended::Error(e), None);
        }
        if Instant::now() >= deadline {
            return done(Ended::Timeout, None);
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
                let code = p.wait_exit(Duration::from_secs(1)).and_then(|s| s.code());
                return done(Ended::Crashed(code), None);
            }
            Sent::TooLarge => {
                self.calls.end_job();
                let e = JobError::new(
                    "PLUGIN_COMMAND_ARGS",
                    "the job does not fit one envelope line",
                );
                return done(Ended::Error(e), None);
            }
            Sent::TimedOut => {
                self.calls.end_job();
                return done(Ended::Timeout, None);
            }
        }
        let mut cancel_due = job.cancel.then(|| Instant::now() + CANCEL_AFTER);
        let mut cancelled: Option<Instant> = None;
        let mut timed_out = false;
        let mut cancel_ignored = false;
        let send_cancel = |p: &mut PluginProcess,
                           at: Instant,
                           cancelled: &mut Option<Instant>,
                           due: &mut Option<Instant>| {
            *cancelled = Some(at);
            *due = None;
            Self::cancel_by(p, &id, at + CANCEL_LIMIT) != Sent::TimedOut
        };
        // Set when a hard limit (the deadline, or the cancel's) passes after the process's exit
        // was already seen: the process did not outlast the limit, so the verdict is its exit's
        // (`PLUGIN_CRASHED`, or what its output had delivered by the limit), never a timeout. Its
        // output is read on to its end, for at most [`CANCEL_LIMIT`] more, but what is received
        // after the limit never changes the verdict.
        let mut exit_drain: Option<Instant> = None;
        let result = loop {
            let now = Instant::now();
            // Enforce the wall-clock deadline and cancel grace on every iteration so a worker
            // that continuously emits progress/diag/alive/call messages cannot outlast them.
            if let Some(end) = exit_drain {
                if now >= end {
                    break Self::crashed(p);
                }
            } else if let Some(c) = cancelled {
                if now >= c + CANCEL_LIMIT {
                    if Self::exited_before(p, c + CANCEL_LIMIT) {
                        exit_drain = Some(now + CANCEL_LIMIT);
                        continue;
                    }
                    cancel_ignored = !timed_out;
                    break Ended::Timeout;
                }
            } else if cancel_due.is_some_and(|c| now >= c) || now >= deadline {
                if now >= deadline && Self::exited_before(p, deadline) {
                    exit_drain = Some(now + CANCEL_LIMIT);
                    continue;
                }
                timed_out = now >= deadline && cancel_due.is_none();
                if !send_cancel(p, now, &mut cancelled, &mut cancel_due) {
                    cancel_ignored = !timed_out;
                    break Ended::Timeout;
                }
                continue;
            }
            let until = match (exit_drain, cancelled, cancel_due) {
                (Some(end), _, _) => end,
                (None, Some(c), _) => c + CANCEL_LIMIT,
                (None, None, Some(c)) => c.min(deadline),
                (None, None, None) => deadline,
            };
            let event = p.recv_stamped(until);
            let now = Instant::now();
            // The verdict's cutoff: the job's deadline, or the cancel's limit once one is sent.
            // A message received after it (a descendant writing on the inherited stdout during
            // the drain) is read and dropped; only the output's end still counts, as the crash.
            // One received by it counts however late the drain passes it on.
            let cutoff = cancelled.map_or(deadline, |c| c + CANCEL_LIMIT);
            let event = match event {
                Some((e, at)) if at > cutoff && e != Event::Eof => None,
                other => other.map(|(e, _)| e),
            };
            match event {
                // Nothing by `until`, or a provisional end (the process exited, its output not
                // yet): a checkpoint, never the job's end. The loop checks the cancel and the
                // deadlines and reads on; only a final `Eof` is a crash.
                None | Some(Event::Exited) => {}
                Some(Event::Msg(WorkerMsg::Call {
                    id: call,
                    method,
                    params,
                })) => {
                    if cancelled.is_none()
                        && cancel_due.is_some()
                        && !send_cancel(p, now, &mut cancelled, &mut cancel_due)
                    {
                        cancel_ignored = !timed_out;
                        break Ended::Timeout;
                    }
                    let after = cancelled.is_some();
                    let reply_until = cancelled.map_or(until, |c| c + CANCEL_LIMIT);
                    if self.answer(p, job, (call, &method, &params), after, reply_until)
                        == Sent::TimedOut
                    {
                        if cancelled.is_some() {
                            cancel_ignored = !timed_out;
                            break Ended::Timeout;
                        }
                        let at = Instant::now();
                        timed_out = at >= deadline || cancel_due.is_none();
                        if !send_cancel(p, at, &mut cancelled, &mut cancel_due) {
                            cancel_ignored = !timed_out;
                            break Ended::Timeout;
                        }
                    }
                }
                Some(Event::Msg(WorkerMsg::Result { job: j, value })) if j == id => {
                    break Ended::Result(value);
                }
                Some(Event::Msg(WorkerMsg::Error { job: j, error, .. })) if j == id => {
                    break Ended::Error(error);
                }
                Some(Event::Msg(WorkerMsg::Progress(p))) => progress.push((ms(now - start), p)),
                Some(Event::Msg(WorkerMsg::Diag { .. } | WorkerMsg::Alive {}))
                | Some(Event::Unknown(_)) => {}
                Some(Event::Msg(m)) => {
                    break Ended::Protocol(format!("a {} message during job {id}", m.type_name()));
                }
                Some(Event::Bad(e)) => break Ended::Protocol(e),
                Some(Event::Eof) => break Self::crashed(p),
            }
        };
        self.calls.end_job();
        let mut run = if timed_out {
            done(Ended::Timeout, None)
        } else {
            let ended_cancel = (!matches!(result, Ended::Timeout))
                .then_some(cancelled)
                .flatten();
            done(result, ended_cancel)
        };
        run.cancel_ignored = cancel_ignored;
        run.progress = progress;
        run
    }
}

#[cfg(test)]
mod tests;

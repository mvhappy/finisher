//! The `file` profile (plan 8L Task 9; Decisions 3–6). For every file command the manifest
//! declares, in a cold process with `in/` and `out/` as the host stages them (`plugin.file` v1):
//! - **import:** a sample input of the first `accepts` type the harness has one for
//!   ([`sample_for`]) is staged in `in/` (its size and BLAKE3 in the run, as the host fills
//!   them) and the fixture is the held snapshot. The answer must be an `Import` result whose
//!   transaction the host would commit: `project:write` held and fin-core applying it to the
//!   fixture (`PLUGIN_TX_INVALID`), as a command's is judged;
//! - **export:** the answer must be an `Export` result of declared files (`FileResult::check`:
//!   each of a `produces` type and an extension of it, no repeat, at most 16 files and 1 GiB) and
//!   `out/` must hold exactly those files after the process exited, by the host's rule 1 and
//!   Decision 6: each present, a regular file with one link and no link in its path, of the
//!   declared size, and nothing else (`FILE_OUTPUT_INVALID {file, reason}`);
//! - **egress:** an import or an export has none: a `net.fetch` is `EGRESS_DENIED`, whatever the
//!   plugin holds, and is a finding;
//! - **cancel:** a second run is cancelled at its first call or 200 ms in and ends within 2 s;
//! - **calls** and **logs** as in the `command` profile.
//!
//! A command the harness cannot run is `FILE_NOT_RUN` (no sample input for its types, no
//! sample arguments, a `publish` direction: brokered egress for a publish arrives with plan 8L
//! Task 10). A plugin that declares no file command is a `USAGE` error.

use std::path::{Path, PathBuf};
use std::time::Instant;

use fin_jobs::KindVersion;
use fin_plugin_api::media_types;
use fin_plugin_api::protocol::{
    FILE_KIND, FILE_KIND_VERSION, FileInput, FileOutput, FileResult, FileRun, FileSnapshot,
};
use fin_plugin_api::schema_subset::CompiledArgs;
use fin_plugin_api::{FileCommandContribution, FileDirection};
use serde_json::{Value, json};

use super::command::Runner;
use super::judge::finding;
use crate::HarnessError;
use crate::fake_host::{Ended, FakeHost, Job, JobBody, JobRun};
use crate::fixtures::{Snapshot, outside_args, sample_args};
use crate::plugin::Plugin;
use crate::report::{FileCommandReport, Report, RunSummary};

/// A sample input of media type `t`: small, well formed, and the same on every run.
fn sample_for(t: &str) -> Option<&'static str> {
    Some(match t {
        "application/x-subrip" => {
            "1\n00:00:01,000 --> 00:00:02,000\nhello world\n\n2\n00:00:02,000 --> 00:00:03,000\nsecond cue\n"
        }
        "text/vtt" => "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nhello world\n",
        "text/x-edl" => {
            "TITLE: fixture\nFCM: NON-DROP FRAME\n\n001  AX  V  C  00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n"
        }
        "application/json" => "{}\n",
        "text/csv" => "a,b\n1,2\n",
        "text/plain" => "sample\n",
        _ => return None,
    })
}

/// The first of `accepts` with a sample: `(type, name, text)`.
fn sample_input(accepts: &[String]) -> Option<(String, String, &'static str)> {
    accepts.iter().find_map(|t| {
        let text = sample_for(t)?;
        let ext = media_types::extensions(t)?.first()?;
        Some((t.clone(), format!("sample.{ext}"), text))
    })
}

fn direction_name(d: FileDirection) -> &'static str {
    match d {
        FileDirection::Import => "import",
        FileDirection::Export => "export",
        FileDirection::Publish => "publish",
    }
}

/// The host's own check of an export's `out/` (`fin-node`'s `plugin_files/out.rs`, included
/// as is): each declared file opened by fin-shm's rule 1 (no link at any component, a regular
/// file with one link, read whole to its declared size), of a declared type's extension, and
/// nothing else in `out/`.
#[allow(dead_code)] // `file_matches` is the placement's, not the check's
#[path = "../../../fin-node/src/plugin_files/out.rs"]
mod host_out;

/// Why the host would refuse `out/` for the declared `files`: `(code, details)`. A refusal is
/// `FILE_OUTPUT_INVALID {file, reason}`; `out/` that cannot be listed or a file that cannot be
/// read is the host's own error (`IO_ERROR`, `SHM_REFUSED`), its details kept to the reason
/// and cause (never a path). The profile passes nothing it cannot verify.
fn out_problem(out: &Path, files: &[FileOutput], produces: &[String]) -> Option<(String, Value)> {
    let e = host_out::check_outputs(out, files, produces, &[]).err()?;
    if e.code == "FILE_OUTPUT_INVALID" {
        return Some((e.code, e.details));
    }
    let mut kept = serde_json::Map::new();
    for key in ["reason", "cause"] {
        if let Some(v) = e.details.get(key) {
            kept.insert(key.into(), v.clone());
        }
    }
    Some((e.code, Value::Object(kept)))
}

/// One file command and what its runs need.
struct Cmd<'a> {
    c: &'a FileCommandContribution,
    args: Value,
    /// An import's sample input: type, name, text.
    input: Option<(String, String, &'static str)>,
}

impl Runner<'_> {
    /// One cold run of `cmd` (`cold` or `cancel`), its directories fresh; the `FileRun` as the
    /// host builds it. Returns the run, the job's `out/` and the `FileRun`.
    fn file_run(
        &mut self,
        cmd: &Cmd<'_>,
        n: usize,
        phase: &'static str,
        snapshot: &Snapshot,
    ) -> Option<(JobRun, PathBuf, FileRun)> {
        let name = cmd.c.name.as_str();
        let dirs = match self.job_dirs(&format!("{n}-{phase}")) {
            Ok(d) => d,
            Err(e) => {
                let details = Value::Object(e.details);
                let f = finding(
                    "answer",
                    &e.code,
                    Some(name),
                    Some(phase),
                    e.message,
                    details,
                );
                self.findings.push(f);
                return None;
            }
        };
        let input = match &cmd.input {
            Some((media_type, file, text)) => {
                if let Err(e) = std::fs::write(dirs.input.join(file), text) {
                    let msg = format!("the sample input could not be staged: {e}");
                    let f = finding(
                        "answer",
                        "IO_ERROR",
                        Some(name),
                        Some(phase),
                        msg,
                        Value::Null,
                    );
                    self.findings.push(f);
                    return None;
                }
                Some(FileInput {
                    name: file.clone(),
                    media_type: media_type.clone(),
                    bytes: text.len() as u64,
                    blake3: blake3::hash(text.as_bytes()).to_hex().to_string(),
                })
            }
            None => None,
        };
        let run = FileRun {
            command: name.into(),
            direction: cmd.c.direction,
            args: cmd.args.clone(),
            input,
            snapshot: Some(FileSnapshot {
                project: snapshot.project.id.clone(),
                branch: "main".into(),
                rev: snapshot.rev,
                held: format!("held-{n}-{phase}"),
            }),
        };
        if let Err(why) = run.check() {
            let f = finding(
                "args",
                "FILE_NOT_RUN",
                Some(name),
                Some(phase),
                format!("the harness built no valid run: {why}"),
                Value::Null,
            );
            self.findings.push(f);
            return None;
        }
        let output = dirs.output.clone();
        self.host.set_job_dirs(Some(dirs));
        self.host.calls.no_egress = true;
        let mut p = self.start(false, Some(name))?;
        if !p
            .hello_kinds
            .contains(&KindVersion::new(FILE_KIND, FILE_KIND_VERSION))
        {
            let msg = format!("hello does not name {FILE_KIND} v{FILE_KIND_VERSION}");
            let f = finding(
                "protocol",
                "PLUGIN_PROTOCOL",
                Some(name),
                Some("hello"),
                msg,
                json!({ "reason": "kind" }),
            );
            self.findings.push(f);
            self.retire(p);
            return None;
        }
        let job = Job {
            command: name,
            body: JobBody::File {
                run: serde_json::to_value(&run).expect("a file run serialises"),
            },
            submitted: Some(Instant::now()),
            timeout: std::time::Duration::from_secs(cmd.c.timeout().into()),
            phase,
            cancel: phase == "cancel",
        };
        let r = self.host.run(&mut p, &job);
        if matches!(r.ended, Ended::Result(_) | Ended::Error(_))
            && let Err(m) = FakeHost::settle(&mut p)
        {
            let f = finding(
                "protocol",
                "PLUGIN_PROTOCOL",
                Some(name),
                Some(phase),
                m,
                json!({ "reason": "exit" }),
            );
            self.findings.push(f);
        }
        self.retire(p);
        Some((r, output, run))
    }

    /// The run's summary: a result judged as the host takes it, any other end as the `command`
    /// profile judges it. An export's declared files go to `files`.
    fn judge_file(
        &mut self,
        cmd: &Cmd<'_>,
        phase: &'static str,
        r: &JobRun,
        out: &Path,
        run: &FileRun,
        files: &mut Vec<(String, String, u64)>,
    ) -> RunSummary {
        let name = cmd.c.name.as_str();
        let Ended::Result(v) = &r.ended else {
            let secs = cmd.c.timeout();
            return self
                .judge
                .run(name, true, secs, phase, r, &mut self.findings);
        };
        let mut summary = RunSummary {
            outcome: "error",
            ms: r.ms,
            ops: None,
            code: None,
            after_cancel_ms: r.after_cancel_ms,
        };
        if phase == "cancel" && r.after_cancel_ms.is_some() {
            let msg = format!("{name} answered a result after its cancel");
            let f = finding(
                "cancel",
                "JOB_NOT_CANCELLED",
                Some(name),
                Some(phase),
                msg,
                Value::Null,
            );
            self.findings.push(f);
            return summary;
        }
        let produces = cmd.c.produces.clone().unwrap_or_default();
        let result = match FileResult::decode_checked(&v.to_string(), run, &produces) {
            Ok(r) => r,
            Err(e) => {
                summary.outcome = "invalid";
                summary.code = Some(e.code.clone());
                let check = if e.code == "FILE_OUTPUT_INVALID" {
                    "output"
                } else {
                    "protocol"
                };
                let msg = format!("{name}'s result is refused: {}", e.message);
                let details = Value::Object(e.details);
                self.findings.push(finding(
                    check,
                    &e.code,
                    Some(name),
                    Some(phase),
                    msg,
                    details,
                ));
                return summary;
            }
        };
        match result {
            FileResult::Import { tx } => {
                summary.outcome = "tx";
                summary.ops = Some(tx.ops.len());
                let fin_plugin_api::protocol::CommandOut::Tx { ops, .. } = tx.into_command_out()
                else {
                    unreachable!("a file transaction is a tx")
                };
                if let Some((code, message, details)) =
                    self.judge.tx_problem(name, true, &v["tx"]["ops"], ops)
                {
                    let check = if code == "PLUGIN_PERMISSION_DENIED" {
                        "permission"
                    } else {
                        "ops"
                    };
                    self.findings.push(finding(
                        check,
                        code,
                        Some(name),
                        Some(phase),
                        message,
                        details,
                    ));
                }
            }
            FileResult::Export { files: declared } => {
                summary.outcome = "files";
                *files = declared
                    .iter()
                    .map(|f| (f.name.clone(), f.media_type.clone(), f.bytes))
                    .collect();
                if let Some((code, details)) = out_problem(out, &declared, &produces) {
                    summary.outcome = "invalid";
                    summary.code = Some(code.clone());
                    let why = details["reason"].as_str().unwrap_or("io").to_owned();
                    let msg = format!("{name}'s out/ is not what its result declares ({why})");
                    self.findings.push(finding(
                        "output",
                        &code,
                        Some(name),
                        Some(phase),
                        msg,
                        details,
                    ));
                }
            }
            FileResult::Publish { .. } => unreachable!("a publish is not run"),
        }
        summary
    }
}

pub fn run(plugin: &Plugin, snapshot: &Snapshot) -> Result<Report, HarnessError> {
    let m = &plugin.manifest;
    let declared = m.contributes.file_commands.as_deref().unwrap_or_default();
    if declared.is_empty() {
        return Err(HarnessError::new(
            "USAGE",
            format!(
                "{} declares no file command: nothing for the file profile to test",
                plugin.name()
            ),
        )
        .with("profile", "file"));
    }
    let mut runner = Runner::new(plugin, snapshot)?;
    let mut reports = Vec::new();
    for (n, c) in declared.iter().enumerate() {
        let mut report = FileCommandReport {
            name: c.name.clone(),
            direction: direction_name(c.direction),
            args: Value::Null,
            input: None,
            skipped: None,
            cold: None,
            cancel: None,
            files: Vec::new(),
        };
        let skip = |runner: &mut Runner<'_>, report: &mut FileCommandReport, why: String| {
            report.skipped = Some(format!("{why}: not run"));
            let f = finding(
                "args",
                "FILE_NOT_RUN",
                Some(&c.name),
                None,
                format!("{} was not tested: {why}", c.name),
                Value::Null,
            );
            runner.findings.push(f);
        };
        if c.direction == FileDirection::Publish {
            skip(
                &mut runner,
                &mut report,
                "a publish needs brokered egress, which this harness does not serve yet".into(),
            );
            reports.push(report);
            continue;
        }
        // The manifest validated, so its schema compiles.
        let schema = CompiledArgs::new(&c.args).map_err(|e| {
            HarnessError::new(
                "PLUGIN_MANIFEST_INVALID",
                format!("{}'s args schema: {}", c.name, e.message),
            )
        })?;
        debug_assert!(FakeHost::check_args(&schema, &outside_args()).is_err());
        let Some(args) = sample_args(&schema, c.args.as_value()) else {
            skip(
                &mut runner,
                &mut report,
                "no sample arguments made from the schema pass it".into(),
            );
            reports.push(report);
            continue;
        };
        report.args = args.clone();
        let input = if c.direction == FileDirection::Import {
            let accepts = c.accepts.as_deref().unwrap_or_default();
            match sample_input(accepts) {
                Some(i) => {
                    report.input = Some(format!("{} ({})", i.1, i.0));
                    Some(i)
                }
                None => {
                    skip(
                        &mut runner,
                        &mut report,
                        format!("the harness has no sample input of {}", accepts.join(", ")),
                    );
                    reports.push(report);
                    continue;
                }
            }
        } else {
            None
        };
        let cmd = Cmd { c, args, input };
        if let Some((r, out, run)) = runner.file_run(&cmd, n, "cold", snapshot) {
            let mut files = Vec::new();
            report.cold = Some(runner.judge_file(&cmd, "cold", &r, &out, &run, &mut files));
            report.files = files;
        }
        if let Some((r, out, run)) = runner.file_run(&cmd, n, "cancel", snapshot) {
            let mut ignored = Vec::new();
            report.cancel = Some(runner.judge_file(&cmd, "cancel", &r, &out, &run, &mut ignored));
        }
        reports.push(report);
    }
    runner.host.set_job_dirs(None);
    let findings = runner.scan_logs();
    Ok(Report {
        ok: findings.is_empty(),
        profile: "file",
        plugin: plugin.name(),
        runtime: plugin.program.runtime(),
        fixture: json!({ "source": snapshot.source, "rev": snapshot.rev }),
        commands: Vec::new(),
        hooks: Vec::new(),
        analyzers: Vec::new(),
        file_commands: reports,
        content: Vec::new(),
        ui: None,
        calls: std::mem::take(&mut runner.host.records),
        findings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A job's `out/` (`jobs/<id>/out`, as the runner lays it out) holding `files`.
    fn out_with(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("jobs").join("01job").join("out");
        std::fs::create_dir_all(&out).unwrap();
        for (name, text) in files {
            std::fs::write(out.join(name), text).unwrap();
        }
        (dir, out)
    }

    /// The refusal of `out` for `files` (each `text/vtt`): `(code, file, reason)`.
    fn problem(out: &Path, files: &[(&str, u64)]) -> Option<(String, Value, Value)> {
        let files: Vec<FileOutput> = files
            .iter()
            .map(|(name, bytes)| FileOutput {
                name: (*name).into(),
                media_type: "text/vtt".into(),
                bytes: *bytes,
            })
            .collect();
        out_problem(out, &files, &["text/vtt".to_string()])
            .map(|(code, d)| (code, d["file"].clone(), d["reason"].clone()))
    }

    fn invalid(file: &str, reason: &str) -> Option<(String, Value, Value)> {
        Some(("FILE_OUTPUT_INVALID".into(), json!(file), json!(reason)))
    }

    #[test]
    fn out_holds_exactly_the_declared_files() {
        let (_t, out) = out_with(&[("a.vtt", "12345")]);
        assert_eq!(problem(&out, &[("a.vtt", 5)]), None);
        // Each rule, against a fixture that breaks exactly it.
        assert_eq!(problem(&out, &[("a.vtt", 4)]), invalid("a.vtt", "size"));
        assert_eq!(
            problem(&out, &[("ghost.vtt", 1)]),
            invalid("ghost.vtt", "missing")
        );
        assert_eq!(problem(&out, &[]), invalid("a.vtt", "undeclared"));
        std::fs::create_dir(out.join("dir.vtt")).unwrap();
        assert_eq!(
            problem(&out, &[("dir.vtt", 0)]),
            invalid("dir.vtt", "notRegular")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_and_a_second_link_are_refused() {
        let (_t, out) = out_with(&[("a.vtt", "12345")]);
        std::os::unix::fs::symlink("a.vtt", out.join("l.vtt")).unwrap();
        assert_eq!(problem(&out, &[("l.vtt", 5)]), invalid("l.vtt", "link"));
        std::fs::remove_file(out.join("l.vtt")).unwrap();
        std::fs::hard_link(out.join("a.vtt"), out.join("h.vtt")).unwrap();
        assert_eq!(problem(&out, &[("h.vtt", 5)]), invalid("h.vtt", "linked"));
    }

    /// `out/` itself a link to a folder holding the declared file: a link at a component of the
    /// file's path, refused as the host refuses it (the file's own metadata would pass).
    #[cfg(unix)]
    #[test]
    fn a_linked_component_is_refused() {
        let (_t, out) = out_with(&[]);
        let real = out.with_file_name("elsewhere");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("a.vtt"), "12345").unwrap();
        std::fs::remove_dir(&out).unwrap();
        std::os::unix::fs::symlink(&real, &out).unwrap();
        assert_eq!(problem(&out, &[("a.vtt", 5)]), invalid("a.vtt", "link"));
    }

    /// `out/` that cannot be listed (or a file that cannot be read) is the host's error, never a
    /// pass: nothing the profile cannot verify passes.
    #[cfg(unix)]
    #[test]
    fn an_unlistable_or_unreadable_out_is_a_problem() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &Path, m: u32| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        };
        let (_t, out) = out_with(&[("a.vtt", "12345")]);
        // Search but no read: each declared file opens, the listing fails.
        mode(&out, 0o300);
        let listed = problem(&out, &[("a.vtt", 5)]);
        mode(&out, 0o700);
        let (code, _, _) = listed.expect("an unlistable out/ is refused");
        assert_eq!(code, "IO_ERROR");
        // A declared file the host cannot read.
        mode(&out.join("a.vtt"), 0o000);
        let read = problem(&out, &[("a.vtt", 5)]);
        mode(&out.join("a.vtt"), 0o600);
        assert!(read.is_some(), "an unreadable output is refused");
    }

    #[test]
    fn a_name_that_is_not_plain_is_not_echoed() {
        let (_t, out) = out_with(&[("ok.vtt", "x"), ("bad name.vtt", "y")]);
        assert_eq!(
            problem(&out, &[("ok.vtt", 1)]),
            invalid("#out", "undeclared")
        );
    }

    #[test]
    fn samples_have_the_type_they_are_for() {
        // Every sample's file name maps back to its type in the host's table.
        for (t, _) in media_types::MEDIA_TYPES {
            if let Some((ty, name, _)) = sample_input(&[(*t).to_string()]) {
                let ext = name.rsplit_once('.').unwrap().1;
                assert_eq!(media_types::type_of_extension(ext), Some(ty.as_str()));
            }
        }
        assert!(sample_input(&["video/mp4".to_string()]).is_none());
    }
}

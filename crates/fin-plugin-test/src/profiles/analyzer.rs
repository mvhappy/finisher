//! The `analyzer` profile (plan 8C Task 26; Decisions 13 and 14). The plugin's `hello` names
//! `plugin.analyze` v1; then, for every analyzer the manifest declares (`contributes.analyzers`),
//! on a synthetic input (fingerprint [`FINGERPRINT`], [`DURATION_MS`] of a 440 Hz sine whose
//! `media.pcm` the fake host serves under the host's rules, `calls::media`):
//! - **cold:** a cold process runs a `plugin.analyze` v1 job (an `AnalyzeRun` as the host builds
//!   it: the recipe from the manifest's id, version and defaults, its artifact id, no models)
//!   with `in/` and `out/`; it answers within [`TIMEOUT`], exits 0, and its result is what the
//!   host commits: one artifact of the declared kind, written to `out/` with exactly its
//!   declared size and BLAKE3 (`PLUGIN_OUTPUT_INVALID {reason}`, `profiles::output`); a result
//!   that names a file it did not write is refused;
//! - **progress:** no stretch over 10 s without a `progress` message (`PROGRESS_CADENCE`); a
//!   run that ends sooner needs none;
//! - **cancel:** a second cold run is cancelled at its first call (that call still answered) or
//!   200 ms in, and ends within 2 s; a run that answered before the cancel without calling is
//!   accepted;
//! - **calls** and **logs** as in the `command` profile.
//!
//! An analyzer that declares `models`, or reads artifacts rather than audio, is not run
//! (`ANALYZER_NOT_RUN`): the harness has no model store and no analysis store. A plugin that
//! declares no analyzer is a `USAGE` error: there is nothing to test.

use std::time::{Duration, Instant};

use fin_core::analysis::Recipe;
use fin_jobs::KindVersion;
use fin_plugin_api::manifest::{AnalyzerContribution, AnalyzerInputs};
use fin_plugin_api::protocol::{ANALYZE_KIND, ANALYZE_KIND_VERSION};
use serde_json::{Value, json};

use super::command::Runner;
use super::judge::finding;
use super::output::{MAX_GAP_MS, judge_result, longest_gap};
use crate::HarnessError;
use crate::calls::Media;
use crate::fake_host::{Ended, FakeHost, Job, JobBody, JobRun};
use crate::fixtures::Snapshot;
use crate::plugin::Plugin;
use crate::report::{AnalyzerReport, Report, RunSummary};

/// The synthetic input's fingerprint.
pub const FINGERPRINT: &str = "fp-fin-plugin-test";
/// The synthetic input's length.
pub const DURATION_MS: u64 = 3_000;
/// How long one run may take (the kind's 4 h is for real inputs).
pub const TIMEOUT: Duration = Duration::from_secs(120);

/// The run the host would build for `a` over the synthetic input.
pub fn analyze_run(a: &AnalyzerContribution) -> Result<Value, HarnessError> {
    let params = a.defaults.clone().unwrap_or_else(|| json!({}));
    let recipe: Recipe = serde_json::from_value(json!({
        "spec": { "analyzer": a.id, "analyzerVersion": a.version, "models": [], "params": params },
        "input": {
            "fingerprint": FINGERPRINT,
            "stream": 0,
            "feed": { "recipe": "pcm16m", "recipeVersion": 1, "renderVersion": 3, "audioVersion": 2, "decoderClass": "fin-codecs" }
        },
        "runtime": { "ort": "none", "provider": "cpu" }
    }))
    .map_err(|e| HarnessError::new("PLUGIN_MANIFEST_INVALID", format!("{}: {e}", a.id)))?;
    recipe.check().map_err(|e| {
        HarnessError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!("{}'s recipe: {}", a.id, e.message),
        )
    })?;
    let artifact = recipe.artifact_ref(a.artifact.clone());
    Ok(json!({
        "analyzer": a.id,
        "artifact": artifact,
        "recipe": recipe,
        "input": { "fingerprint": FINGERPRINT, "durationMs": DURATION_MS },
        "params": params,
        "models": []
    }))
}

impl Runner<'_> {
    /// One cold run of `a` (`cold` or `cancel`), its directories fresh.
    fn analyze_run(
        &mut self,
        a: &AnalyzerContribution,
        run: &Value,
        n: usize,
        phase: &'static str,
    ) -> Option<(JobRun, std::path::PathBuf)> {
        let dirs = match self.job_dirs(&format!("{n}-{phase}")) {
            Ok(d) => d,
            Err(e) => {
                let details = Value::Object(e.details);
                let f = finding(
                    "answer",
                    &e.code,
                    Some(&a.id),
                    Some(phase),
                    e.message,
                    details,
                );
                self.findings.push(f);
                return None;
            }
        };
        let output = dirs.output.clone();
        self.host.calls.media = Some(Media::new(dirs.input.clone(), FINGERPRINT, DURATION_MS));
        self.host.set_job_dirs(Some(dirs));
        let submitted = Some(Instant::now());
        let mut p = self.start(false, Some(&a.id))?;
        if !p
            .hello_kinds
            .contains(&KindVersion::new(ANALYZE_KIND, ANALYZE_KIND_VERSION))
        {
            let msg = format!("hello does not name {ANALYZE_KIND} v{ANALYZE_KIND_VERSION}");
            let f = finding(
                "protocol",
                "PLUGIN_PROTOCOL",
                Some(&a.id),
                Some("hello"),
                msg,
                json!({ "reason": "kind" }),
            );
            self.findings.push(f);
            self.retire(p);
            return None;
        }
        let job = Job {
            command: &a.id,
            body: JobBody::Analyze { run: run.clone() },
            submitted,
            timeout: TIMEOUT,
            phase,
            cancel: phase == "cancel",
        };
        let r = self.host.run(&mut p, &job);
        self.host.calls.media = None;
        if matches!(r.ended, Ended::Result(_) | Ended::Error(_))
            && let Err(m) = FakeHost::settle(&mut p)
        {
            let f = finding(
                "protocol",
                "PLUGIN_PROTOCOL",
                Some(&a.id),
                Some(phase),
                m,
                json!({ "reason": "exit" }),
            );
            self.findings.push(f);
        }
        self.retire(p);
        Some((r, output))
    }

    /// The run's summary: a result judged as the host commits it, any other end as the
    /// `command` profile judges it.
    fn judge_analyze(
        &mut self,
        a: &AnalyzerContribution,
        phase: &'static str,
        run: &JobRun,
        out: &std::path::Path,
    ) -> RunSummary {
        let Ended::Result(v) = &run.ended else {
            let secs = u16::try_from(TIMEOUT.as_secs()).unwrap_or(u16::MAX);
            return self
                .judge
                .run(&a.id, false, secs, phase, run, &mut self.findings);
        };
        let mut summary = RunSummary {
            outcome: "artifact",
            ms: run.ms,
            ops: None,
            code: None,
            after_cancel_ms: run.after_cancel_ms,
        };
        if phase == "cancel" && run.after_cancel_ms.is_some() {
            summary.outcome = "error";
            let msg = format!("{} answered a result after its cancel", a.id);
            let f = finding(
                "cancel",
                "JOB_NOT_CANCELLED",
                Some(&a.id),
                Some(phase),
                msg,
                Value::Null,
            );
            self.findings.push(f);
            return summary;
        }
        if let Err((_, message, details)) = judge_result(v, &a.artifact, out, DURATION_MS) {
            summary.outcome = "invalid";
            summary.code = Some("PLUGIN_OUTPUT_INVALID".into());
            let f = finding(
                "output",
                "PLUGIN_OUTPUT_INVALID",
                Some(&a.id),
                Some(phase),
                message,
                details,
            );
            self.findings.push(f);
        }
        summary
    }
}

pub fn run(plugin: &Plugin, snapshot: &Snapshot) -> Result<Report, HarnessError> {
    let m = &plugin.manifest;
    if m.contributes.analyzers.is_empty() {
        return Err(HarnessError::new(
            "USAGE",
            format!(
                "{} declares no analyzer: nothing for the analyzer profile to test",
                plugin.name()
            ),
        )
        .with("profile", "analyzer"));
    }
    let mut runner = Runner::new(plugin, snapshot)?;
    let mut reports = Vec::new();
    for (n, a) in m.contributes.analyzers.iter().enumerate() {
        let mut report = AnalyzerReport {
            id: a.id.clone(),
            artifact: a.artifact.as_str().into_owned(),
            skipped: None,
            cold: None,
            cancel: None,
            progress: 0,
            longest_gap_ms: None,
        };
        let audio = matches!(a.inputs, AnalyzerInputs::Audio { .. });
        if !a.models.is_empty() || !audio {
            let why = if audio {
                "it declares models, which this harness does not provide"
            } else {
                "it reads artifacts, which this harness does not store"
            };
            report.skipped = Some(format!("{why}: not run"));
            let msg = format!("{} was not tested: {why}", a.id);
            runner.findings.push(finding(
                "args",
                "ANALYZER_NOT_RUN",
                Some(&a.id),
                None,
                msg,
                Value::Null,
            ));
            reports.push(report);
            continue;
        }
        let job = match analyze_run(a) {
            Ok(j) => j,
            Err(e) => {
                report.skipped = Some(format!("no run can be built: {}", e.message));
                let details = Value::Object(e.details);
                runner.findings.push(finding(
                    "args",
                    "ANALYZER_NOT_RUN",
                    Some(&a.id),
                    None,
                    e.message,
                    details,
                ));
                reports.push(report);
                continue;
            }
        };
        if let Some((r, out)) = runner.analyze_run(a, &job, n, "cold") {
            report.cold = Some(runner.judge_analyze(a, "cold", &r, &out));
            let at: Vec<u64> = r.progress.iter().map(|(ms, _)| *ms).collect();
            let gap = longest_gap(&at, r.ms);
            report.progress = at.len();
            report.longest_gap_ms = Some(gap);
            if gap > MAX_GAP_MS {
                let msg = format!("{} went {gap} ms without a progress message", a.id);
                let details = json!({ "gapMs": gap, "maxMs": MAX_GAP_MS });
                runner.findings.push(finding(
                    "progress",
                    "PROGRESS_CADENCE",
                    Some(&a.id),
                    Some("cold"),
                    msg,
                    details,
                ));
            }
        }
        if let Some((r, out)) = runner.analyze_run(a, &job, n, "cancel") {
            report.cancel = Some(runner.judge_analyze(a, "cancel", &r, &out));
        }
        reports.push(report);
    }
    runner.host.set_job_dirs(None);
    let findings = runner.scan_logs();
    Ok(Report {
        ok: findings.is_empty(),
        profile: "analyzer",
        plugin: plugin.name(),
        runtime: plugin.program.runtime(),
        fixture: json!({ "source": "synthetic", "fingerprint": FINGERPRINT, "durationMs": DURATION_MS }),
        commands: Vec::new(),
        hooks: Vec::new(),
        analyzers: reports,
        file_commands: Vec::new(),
        content: Vec::new(),
        ui: None,
        calls: std::mem::take(&mut runner.host.records),
        findings,
    })
}

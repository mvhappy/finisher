//! Template size classes in a look (#238, sub-project 6 spec §11.1): a template raster above
//! the classes its listed verdicts cover (`in/template-checks.json`) is decided before thorvg
//! draws it. A kept refusal at or below its class skips it `TEMPLATE_INVALID {reason, side}`;
//! with neither a pass nor a refusal for its class, the worker asks the host (the host call
//! `media.templateSizeCheck {fingerprint, blake3, side}`), which runs that class's check and
//! waits for it within the job's budget, answering the verdicts it then holds for those bytes
//! (`{checked}`, or `{}` when it has none to give). The template draws if they cover the class;
//! else it is skipped `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side}`, retryable (the check
//! goes on in the background, and the look's end asks for it again). The job reports progress
//! before and after the question, so the wait does not count against its stall limit. One
//! question per (bytes, class) per job: every later frame takes its answer. Without a host
//! (`--replay`, tests' pictures) nothing is asked.

use std::cell::RefCell;
use std::collections::HashMap;

use fin_compositor::LayerIssue;
use fin_jobs::worker::{CancelToken, JobCtx, Reporter};
use fin_jobs::{Progress, ProgressUnit};
use fin_media::Size;
use fin_media::jobs::{ManifestAsset, SizeCover, TemplateChecked, template_size_class};
use serde_json::json;

/// The host call (`apps/finisherd/src/media/template-size-wait.ts`).
pub(crate) const SIZE_CALL: &str = "media.templateSizeCheck";

/// A job's questions to the host about size classes, and their answers.
#[derive(Default)]
pub(crate) struct SizeAsk {
    host: Option<(Reporter, CancelToken)>,
    answers: RefCell<HashMap<(String, u32), Option<TemplateChecked>>>,
}

impl SizeAsk {
    /// Questions to the host of the job `ctx` runs.
    pub(crate) fn host(ctx: &JobCtx<'_>) -> SizeAsk {
        SizeAsk {
            host: Some((ctx.reporter(), ctx.cancel_token())),
            answers: RefCell::default(),
        }
    }

    /// A job whose host already answered `answer` for (`blake3`, `class`) (tests).
    #[cfg(test)]
    pub(crate) fn answered(blake3: &str, class: u32, answer: Option<TemplateChecked>) -> SizeAsk {
        let ask = SizeAsk::default();
        ask.answers
            .borrow_mut()
            .insert((blake3.to_owned(), class), answer);
        ask
    }

    /// The host's verdicts of `check`'s bytes once it has checked `class` (or given up within
    /// its wait); `None`: no answer (no host, a failed call, another file's verdicts).
    fn ask(&self, check: &TemplateChecked, class: u32) -> Option<TemplateChecked> {
        let key = (check.blake3.clone(), class);
        if let Some(a) = self.answers.borrow().get(&key) {
            return a.clone();
        }
        let answer = self.host.as_ref().and_then(|(reporter, token)| {
            let params =
                json!({ "fingerprint": check.fingerprint, "blake3": check.blake3, "side": class });
            // The job reports nothing while it waits, so a report on each side of the wait keeps
            // the host's stall watch (`no begin, item or progress`) from taking it for stalled:
            // the host waits at most half the stall limit, and the draw after starts afresh.
            reporter.progress(waiting());
            let answered = reporter.call_until(SIZE_CALL, params, token);
            reporter.progress(waiting());
            let v = answered.ok()?;
            let c: TemplateChecked = serde_json::from_value(v.get("checked")?.clone()).ok()?;
            (c.fingerprint == check.fingerprint && c.blake3 == check.blake3).then_some(c)
        });
        self.answers.borrow_mut().insert(key, answer.clone());
        answer
    }
}

/// The progress report around a size question (`SizeAsk::ask`).
fn waiting() -> Progress {
    Progress::new(0.0, ProgressUnit::Items).phase(SIZE_CALL)
}

/// Whether `asset`'s template may be drawn at `raster` under `check` (module docs); `ask`: the
/// job's questions to the host, when it has one.
pub(super) fn size_gate(
    asset: &ManifestAsset,
    check: &TemplateChecked,
    raster: Size,
    ask: Option<&SizeAsk>,
) -> Result<(), LayerIssue> {
    let class = template_size_class(raster);
    let asked;
    let check = match (check.covers(class), ask) {
        (SizeCover::Unchecked, Some(a)) => match a.ask(check, class) {
            Some(c) => {
                asked = c;
                &asked
            }
            None => check,
        },
        _ => check,
    };
    let (a, fp) = (&asset.asset, &asset.fingerprint);
    let (code, details) = match check.covers(class) {
        SizeCover::Checked => return Ok(()),
        SizeCover::Refused(r) => (
            "TEMPLATE_INVALID",
            json!({ "reason": r.reason, "side": r.side, "asset": a, "fingerprint": fp }),
        ),
        SizeCover::Unchecked => (
            "TEMPLATE_UNCHECKED",
            json!({ "reason": "sizeUnchecked", "side": class, "asset": a, "fingerprint": fp, "retryable": true }),
        ),
    };
    Err(LayerIssue {
        code: code.into(),
        details,
    })
}

#[cfg(test)]
#[path = "lotties_size_tests.rs"]
mod tests;

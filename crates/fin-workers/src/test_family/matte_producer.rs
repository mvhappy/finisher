//! `media.testMatteProducer` v1 (6D Task 17, feature `test-hooks`): the stand-in for sub-project
//! 8's matte producers. It writes `frames` frames of a moving circle's alpha
//! (`fin_media::testing::moving_circle`) as `out/alpha-NNNNNN.bin` chunks of the `media.matteEncode`
//! layout (`fin_media::jobs::chunk_header`), which the host copies into a matte job's `in/` after
//! this process exited. Cold and single-use, like the kind that reads its output.

use std::io::Write;

use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::Size;
use fin_media::jobs::{
    TestMatteProducerParams, TestMatteProducerResult, chunk_count, chunk_file, chunk_header,
};
use fin_media::testing::moving_circle;
use fin_shm::JobDir;
use serde_json::Value;

pub const KIND: &str = "media.testMatteProducer";

fn failed(e: fin_core::CoreError) -> JobError {
    JobError::new(e.code, e.message).with_details(e.details)
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: bool) -> Result<Value, JobError> {
    if warm {
        return Err(JobError::new(
            "JOB_KIND_UNKNOWN",
            "media.testMatteProducer runs only in a cold, single-use worker",
        ));
    }
    let p: TestMatteProducerParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    p.check().map_err(failed)?;
    let dir = JobDir::resolve(&ctx.dirs().job).map_err(failed)?;
    let size = Size::new(p.width, p.height);
    let chunks = chunk_count(p.frames, size);
    for k in 0..chunks {
        if ctx.cancelled().is_some() {
            return Err(JobError::cancelled());
        }
        let h = chunk_header(k, p.frames, size);
        let mut f = fin_shm::create_output(&dir.output().join(chunk_file(k))).map_err(failed)?;
        let io = |e: std::io::Error| JobError::new("IO_ERROR", e.to_string());
        f.write_all(&h.encode()).map_err(io)?;
        for i in h.first..h.first + h.count {
            f.write_all(&moving_circle(size, i)).map_err(io)?;
        }
        f.sync_all().map_err(io)?;
    }
    let result = TestMatteProducerResult {
        frames: p.frames,
        chunks,
        width: p.width,
        height: p.height,
    };
    serde_json::to_value(result).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}

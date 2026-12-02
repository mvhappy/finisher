//! The backends a media job opens (plan 6B-1 Task 8 review round 2): the worker's own set
//! (`fin_codecs::probe::backends()`, [`Warm::probe`](super::Warm)) less what the capability
//! report the host planned with left out, which the kinds' `prepare` hands over as
//! `start.job.extra.avoid` ([`BackendAvoid`]: the report's dropped decoders and excluded
//! encoders). Every kind opens its decoders and encoders from the result
//! ([`Warm::backends`](super::Warm)): `media.look` (originals and proxies alike),
//! `media.thumbs` (from an original or a proxy), `media.proxy` (decode and encode) and
//! `media.probeDeep`, so no job opens a backend the probe found failing or hung, without the
//! worker probing again (a cold worker's probe costs about 0.5 s). `media.probeDeep` is no
//! exception: it reports what the jobs decode with, and `fin media caps` reports why a backend
//! was left out. No avoid set (no report yet, `--replay`): the worker's full set.
//! `media.capabilities` probes the full set, never the job's.

use fin_codecs::ProbeResult;
use fin_jobs::{JobError, StartJob};
use fin_media::jobs::BackendAvoid;

/// The avoid set of `job` (`extra.avoid`), empty when the host sent none.
pub(crate) fn avoid_of(job: &StartJob) -> Result<BackendAvoid, JobError> {
    match job.extra.as_ref().and_then(|e| e.get("avoid")) {
        None => Ok(BackendAvoid::default()),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("extra.avoid: {e}"))),
    }
}

/// This machine's backends; in test-hooks builds with `FIN_TEST_FAKE_DECODER=<backend>:<codec>`
/// (a `fin_media::backend` name and a codec's wire name), a fake hardware decoder of that name
/// whose every packet fails (`DECODE_FAILED`) goes first: a platform decoder that opens but does
/// not decode, on any machine. `<backend>:<codec>:failOpen` makes one whose `open` fails
/// instead, so the next candidate decodes (6E Task 16 review: the job reports that one);
/// `<backend>:<codec>:hang` one whose `send` never returns (6B-2 Decision 9: as `d3d11va`, a
/// session's hang, its fallback and the worker's retirement), `:hangOnce` one whose first
/// session hangs and whose later opens fail. A hanging `send` writes
/// `fin_codecs::testing::fake::HANG_NOTICE` to stderr, the test's signal that the decode is
/// reached.
pub(crate) fn machine() -> ProbeResult {
    machine_on(None)
}

/// [`machine`] for the compositor's adapter: on Windows, Media Foundation's backends of that
/// GPU (plan 6B-1 Task 8, `fin_codecs::probe::backends_on`); elsewhere the same set.
pub(crate) fn machine_on(adapter: Option<fin_codecs::AdapterBinding>) -> ProbeResult {
    with_fake(fin_codecs::probe::backends_on(adapter))
}

#[cfg(feature = "test-hooks")]
fn with_fake(p: ProbeResult) -> ProbeResult {
    use fin_codecs::testing::fake::{DecodeBehaviour, FakeDecoderBackend};
    let Ok(spec) = std::env::var("FIN_TEST_FAKE_DECODER") else {
        return p;
    };
    let (name, rest) = spec
        .split_once(':')
        .expect("FIN_TEST_FAKE_DECODER=<backend>:<codec>[:failOpen|:hang|:hangOnce]");
    let (codec, behaviour) = match rest.split_once(':') {
        Some((codec, "failOpen")) => (codec, DecodeBehaviour::FailOpen),
        Some((codec, "hang")) => (codec, DecodeBehaviour::Hang),
        Some((codec, "hangOnce")) => (codec, DecodeBehaviour::HangOnce),
        Some((_, other)) => panic!("FIN_TEST_FAKE_DECODER: {other} is no behaviour"),
        None => (rest, DecodeBehaviour::Corrupt),
    };
    let name = fin_media::backend::backend(name)
        .unwrap_or_else(|| panic!("FIN_TEST_FAKE_DECODER: {name} is no backend"))
        .name;
    let codec: fin_media::VideoCodec = serde_json::from_value(codec.into())
        .unwrap_or_else(|e| panic!("FIN_TEST_FAKE_DECODER: {codec}: {e}"));
    let fake = FakeDecoderBackend::new(name, true, &[codec])
        .behaving(behaviour)
        .announcing_hangs();
    let mut decoders: Vec<std::sync::Arc<dyn fin_codecs::DecoderBackend>> = vec![fake.arc()];
    decoders.extend(p.decoders().iter().cloned());
    ProbeResult::new(decoders, p.encoders().to_vec())
}

#[cfg(not(feature = "test-hooks"))]
fn with_fake(p: ProbeResult) -> ProbeResult {
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn job(extra: Option<serde_json::Value>) -> StartJob {
        StartJob {
            id: "j".into(),
            kind: "media.look".into(),
            kind_version: 1,
            params: json!({}),
            checkpoint: None,
            attempt: 1,
            extra,
        }
    }

    #[test]
    fn the_avoid_set_comes_from_extra() {
        assert!(avoid_of(&job(None)).unwrap().is_empty());
        assert!(
            avoid_of(&job(Some(json!({ "reads": [] }))))
                .unwrap()
                .is_empty()
        );
        let a = avoid_of(&job(Some(json!({
            "avoid": { "decoders": [{ "backend": "videotoolbox", "codec": "av1" }] }
        }))))
        .unwrap();
        assert!(a.decoder("videotoolbox", fin_media::VideoCodec::Av1));
        let e = avoid_of(&job(Some(json!({ "avoid": { "decoders": "all" } })))).unwrap_err();
        assert_eq!(e.code, "JOB_PARAMS_INVALID");
    }
}

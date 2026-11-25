//! Temporary pin (#230, arch-registries plan Task 7 Step 1): the `(kind, version)` list
//! `jobKindVersions` answers, in order, with and without `test-hooks`, while the media kinds'
//! descriptors move into `fin-media`. The crate is a napi `cdylib`, so this includes the module.

#[path = "../src/jobhost/params.rs"]
#[allow(dead_code)]
mod params;

const LIBRARY: &[(&str, u32)] = &[
    ("library.scan", 1),
    ("library.probe", 1),
    ("library.hash", 1),
    ("media.hash", 1),
];

#[cfg(feature = "test-hooks")]
const TEST: &[(&str, u32)] = &[
    ("test.sleep", 1),
    ("test.echo", 1),
    ("test.progressFlood", 1),
    ("test.warm", 1),
    ("test.crash", 1),
    ("test.hang", 1),
    ("test.stall", 1),
    ("test.spawn", 1),
    ("test.files", 1),
    ("test.checkpoint", 1),
    ("test.oom", 1),
    ("test.call", 1),
    ("test.diag", 1),
    ("test.garbage", 1),
    ("test.exitAfterResult", 1),
    ("test.helper", 1),
    ("test.badHello", 1),
    ("test.pluginMinor", 1),
    ("test.fail", 1),
    ("test.stage", 1),
];
#[cfg(not(feature = "test-hooks"))]
const TEST: &[(&str, u32)] = &[];

const MEDIA: &[(&str, u32)] = &[
    ("media.look", 1),
    ("media.capabilities", 2),
    ("media.probeDeep", 1),
    ("media.proxy", 1),
    ("media.thumbs", 1),
    ("media.frames", 1),
    ("media.pcm", 1),
    ("media.waveform", 1),
    ("media.listen", 1),
    ("media.shaderCache", 1),
    ("media.svgCheck", 2),
    ("media.templateCheck", 2),
    ("media.templateSizeCheck", 1),
    ("media.encoderQuality", 1),
    ("media.render", 1),
    ("media.matteEncode", 1),
    ("media.previewFrames", 1),
    ("media.testMatteProducer", 1),
];

const PLUGIN: &[(&str, u32)] = &[("plugin.command", 1), ("plugin.hook", 1)];

#[test]
fn job_kind_versions_pin() {
    let got: Vec<(String, u32)> = params::job_kind_versions()
        .into_iter()
        .map(|k| (k.kind, k.version))
        .collect();
    let want: Vec<(String, u32)> = [LIBRARY, TEST, MEDIA, PLUGIN]
        .concat()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    assert_eq!(got, want);
}

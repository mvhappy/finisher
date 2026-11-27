//! The bundled `@finisher/speech` manifest against this binary (8C Task 21): the analyzer id,
//! its version's `+s<SPEECH_VERSION>`, the models it names and the params the host accepts
//! must be what `speech::run` serves. Every `endRules` value the schema allows is a rule this
//! build runs (no end corrector ships yet, so none needs it), its keys are the six tags, and the
//! defaults name `raw` for each.

use std::str::FromStr;

use fin_analyze::speech::{ANALYZER, PARAKEET, SILERO, WAV2VEC2, WHISPER};
use fin_speech::boundary::rules::EndRule;
use serde_json::Value;

const MANIFEST: &str =
    include_str!("../../../resources/plugins/bundled/speech/finisher-plugin.json");
const TAGS: [&str; 6] = ["en", "uk", "de", "es", "fr", "pt"];

fn analyzer() -> Value {
    let m: Value = serde_json::from_str(MANIFEST).unwrap();
    assert_eq!(m["contributes"]["analyzers"].as_array().unwrap().len(), 1);
    m["contributes"]["analyzers"][0].clone()
}

#[test]
fn manifest_names_this_analyzer_and_its_models() {
    let a = analyzer();
    assert_eq!(a["id"], ANALYZER);
    let version = a["version"].as_str().unwrap();
    assert!(
        version.ends_with(&format!("+s{}", fin_speech::SPEECH_VERSION)),
        "{version} must carry +s{}",
        fin_speech::SPEECH_VERSION
    );
    let models: Vec<&str> = a["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(models, [SILERO, PARAKEET, WHISPER, WAV2VEC2]);
    assert_eq!(a["appliesTo"]["languages"], serde_json::json!([]));
}

#[test]
fn every_allowed_end_rule_runs_here() {
    let a = analyzer();
    let rules = &a["params"]["properties"]["endRules"];
    assert_eq!(rules["additionalProperties"], false);
    let keys: Vec<&String> = rules["properties"].as_object().unwrap().keys().collect();
    let mut want: Vec<&str> = TAGS.to_vec();
    want.sort_unstable();
    assert_eq!(keys, want);
    for tag in TAGS {
        let forms = rules["properties"][tag]["enum"].as_array().unwrap();
        assert!(forms.iter().any(|f| f == "raw"));
        for f in forms {
            let rule = EndRule::from_str(f.as_str().unwrap())
                .unwrap_or_else(|e| panic!("{f}: {}", e.message));
            assert!(
                !rule.needs_corrector(),
                "{f} needs the end corrector, which does not ship"
            );
            assert_eq!(
                rule.to_string(),
                f.as_str().unwrap(),
                "one rule, one spelling"
            );
        }
        assert_eq!(a["defaults"]["endRules"][tag], "raw");
    }
    // The raw family, all of it.
    let all = EndRule::candidates()
        .into_iter()
        .filter(|r| !r.needs_corrector())
        .count();
    assert_eq!(
        rules["properties"]["en"]["enum"].as_array().unwrap().len(),
        all
    );
}

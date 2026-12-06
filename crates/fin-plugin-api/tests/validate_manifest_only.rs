//! `check_manifest`: install's validation without the package's files, the host or the source
//! (plan 8L Task 12), which the registry reads an installed manifest through.

use crate::support;

use fin_plugin_api::features::Feature;
use fin_plugin_api::{ContributionKind, SourceClass, check_manifest};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, set};

fn manifest_only(v: &Value) -> Vec<String> {
    reasons(check_manifest(&serde_json::to_vec(v).unwrap()))
}

#[test]
fn valid_manifests_pass() {
    for name in ["content-pack", "code-node", "code-native", "speech"] {
        assert_eq!(
            manifest_only(&fixture(name)),
            Vec::<String>::new(),
            "{name}"
        );
    }
}

/// What install refuses on the manifest alone, this refuses too, with the same reasons as install
/// on a host that consumes every kind (this one may refuse a kind it does not consume as
/// unsupported first: refused either way).
#[test]
fn refuses_what_install_refuses_on_the_manifest_alone() {
    let wf = json!({
        "name": "auto-cut",
        "title": "wf.title",
        "params": { "type": "object", "additionalProperties": false },
        "steps": [{ "run": "project.status", "args": {} }]
    });
    for (v, reason) in [
        (
            set(fixture("content-pack"), "/version", json!("1.2.0+local")),
            "buildMetadata",
        ),
        (
            set(
                fixture("content-pack"),
                "/permissions",
                json!([{ "perm": "project:read" }]),
            ),
            "contentPermissions",
        ),
        (
            set(
                fixture("content-pack"),
                "/publisher/url",
                json!("http://acme.example.org"),
            ),
            "https",
        ),
        (
            set(
                fixture("content-pack"),
                "/contributes/workflows",
                json!([wf.clone(), wf]),
            ),
            "duplicateWorkflow",
        ),
    ] {
        assert_eq!(manifest_only(&v), [reason], "{v}");
        let mut every_kind = ctx(SourceClass::Registry);
        every_kind
            .features
            .extend(ContributionKind::ALL.iter().map(|k| Feature::Kind(*k).id()));
        let install = reasons(check_with(&v, &MemFiles::full(), &every_kind));
        assert!(install.contains(&reason.to_string()), "{v}: {install:?}");
    }
}

/// A check that needs the host, the package's files or the source is not run: these refusals
/// are install's on this host or from this source only.
#[test]
fn skips_host_file_and_source_checks() {
    let incompatible = set(fixture("content-pack"), "/hostApi", json!("^9.0"));
    let reserved = set(fixture("content-pack"), "/id", json!("@finisher/captions"));
    let missing_file = set(
        fixture("content-pack"),
        "/contributes/captionStyles/0/file",
        json!("styles/absent.json"),
    );
    let gpl = set(fixture("content-pack"), "/license", json!("GPL-3.0-only"));
    for v in [incompatible, reserved, missing_file, gpl.clone()] {
        assert_eq!(manifest_only(&v), Vec::<String>::new(), "{v}");
    }
    // Refused for a bundled plugin, not by the manifest alone.
    let bundled = support::check_with(
        &gpl,
        &support::MemFiles::full(),
        &support::ctx(SourceClass::Bundled),
    );
    assert_eq!(reasons(bundled), ["licenceCopyleft"]);
}

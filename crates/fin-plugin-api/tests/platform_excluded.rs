//! #481: whether a package's platforms exclude this host, the one check behind the validator's
//! `PLUGIN_PLATFORM {platforms, platform}` and registry search's `Listing.platformExcluded`.

use crate::support;

use fin_plugin_api::{Platform, PluginKind, SourceClass, ValidateCtx, platform_excluded};
use serde_json::json;
use support::{MemFiles, check_with, ctx, fixture, set};

#[test]
fn only_a_code_plugin_with_a_list_and_a_known_host_is_excluded() {
    use Platform::*;
    let got = platform_excluded(
        PluginKind::Code,
        &[LinuxX64, LinuxArm64, DarwinArm64, LinuxX64],
        Some(Win32X64),
    )
    .unwrap();
    // Sorted by spelling (not the enum's order) and once each.
    assert_eq!(
        serde_json::to_value(&got).unwrap(),
        json!({ "platforms": ["darwin-arm64", "linux-arm64", "linux-x64"], "platform": "win32-x64" })
    );
    assert_eq!(
        got.message(),
        "the plugin runs on darwin-arm64, linux-arm64, linux-x64, not win32-x64"
    );
    // Listed, empty, a content pack, an unknown host: never excluded.
    assert!(platform_excluded(PluginKind::Code, &[Win32X64], Some(Win32X64)).is_none());
    assert!(platform_excluded(PluginKind::Code, &[], Some(Win32X64)).is_none());
    assert!(platform_excluded(PluginKind::Content, &[LinuxX64], Some(Win32X64)).is_none());
    assert!(platform_excluded(PluginKind::Code, &[LinuxX64], None).is_none());
}

#[test]
fn the_validator_gives_the_same_details() {
    let mut c: ValidateCtx = ctx(SourceClass::Registry);
    c.platform = Some(Platform::Win32Arm64);
    let v = set(
        fixture("code-node"),
        "/platforms",
        json!(["linux-x64", "darwin-arm64", "linux-arm64"]),
    );
    let errs = check_with(&v, &MemFiles::full(), &c).unwrap_err();
    let e = errs.iter().find(|e| e.code == "PLUGIN_PLATFORM").unwrap();
    let want = platform_excluded(
        PluginKind::Code,
        &[
            Platform::LinuxX64,
            Platform::DarwinArm64,
            Platform::LinuxArm64,
        ],
        c.platform,
    )
    .unwrap();
    assert_eq!(
        serde_json::Value::from(e.details.clone()),
        serde_json::to_value(&want).unwrap()
    );
    assert_eq!(e.message, want.message());
}

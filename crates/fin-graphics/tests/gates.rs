//! The DECLARED default feature set is `image` and `svg`, pure and without `lottie` (6D Task 1):
//! the thorvg-backed Lottie path is native only and off unless asked for. Read from the manifest,
//! not `cfg!`, because workspace feature unification may enable `lottie` in this very build.

#[test]
fn declared_default_features_are_image_and_svg_without_lottie() {
    let manifest = include_str!("../Cargo.toml");
    let features = manifest
        .split("[features]")
        .nth(1)
        .expect("a [features] table");
    let features = features.split("\n[").next().unwrap();
    let line = features
        .lines()
        .find(|l| l.trim_start().starts_with("default"))
        .expect("a `default` feature list");
    let list = line
        .split_once('[')
        .and_then(|(_, r)| r.split_once(']'))
        .expect("a bracketed list")
        .0;
    let mut names: Vec<&str> = list
        .split(',')
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["image", "svg"],
        "default features are exactly image and svg"
    );
    assert!(!names.contains(&"lottie"), "lottie is off by default");
}

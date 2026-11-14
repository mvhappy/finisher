//! The default feature set is `image` and `svg`, pure and without `lottie` (6D Task 1): the
//! thorvg-backed Lottie path is native only and off unless asked for.

#[test]
#[allow(clippy::assertions_on_constants)]
fn default_features_build_without_lottie() {
    assert!(cfg!(feature = "image"), "image is a default feature");
    assert!(cfg!(feature = "svg"), "svg is a default feature");
    assert!(!cfg!(feature = "lottie"), "lottie is off by default");
}

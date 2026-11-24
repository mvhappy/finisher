//! Which libvpx `third_party/libvpx` holds, and the targets this crate has a configuration for
//! (6B-2 plan Task 9). Shared by `build.rs` (which refuses any other release) and the crate's
//! unit tests, so the check itself is tested.
//!
//! The source lists are libvpx's own (`make libvpx_srcs.txt` for the configuration), committed
//! per target as `config/<triple>/sources.txt` by `scripts/gen-vpx-config.mjs` with the
//! generated headers. A submodule at another release fails the build until that script is
//! re-run for it and the result reviewed.

/// The libvpx release `third_party/libvpx` is pinned to.
pub const VERSION: &str = "1.17.0";

/// The Rust targets `config/` has a configuration for: the shipped Linux targets.
pub const TARGETS: &[&str] = &["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"];

/// The release a `CHANGELOG` names first (`2026-08-07 v1.17.0 "Yellowbilled Duck"`).
pub fn changelog_version(changelog: &str) -> Option<&str> {
    let first = changelog.lines().next()?;
    let mut words = first.split_whitespace();
    let _date = words.next()?;
    words.next()?.strip_prefix('v')
}

/// `Ok` when `changelog` is [`VERSION`]'s.
pub fn check(changelog: &str) -> Result<(), String> {
    match changelog_version(changelog) {
        Some(VERSION) => Ok(()),
        found => Err(format!(
            "third_party/libvpx is libvpx {}, not {VERSION}: re-run `node scripts/gen-vpx-config.mjs` \
             for it, review the source lists and headers it writes under crates/fin-vpx-sys/config, \
             then update VERSION, third_party/native.json and the notices",
            found.unwrap_or("of an unknown release")
        )),
    }
}

/// The C, nasm and `.S` files listed in a `sources.txt`, in order.
pub fn sources(list: &str) -> Vec<&str> {
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// The extra compiler flags libvpx's `build/make/Makefile` gives a C file by its name's suffix
/// (x86 intrinsics files; the Arm extension files are not in a Neon-only configuration).
pub fn intrinsics_flags(file: &str) -> &'static [&'static str] {
    const RULES: &[(&str, &[&str])] = &[
        ("_sse2.c", &["-msse2"]),
        ("_ssse3.c", &["-mssse3"]),
        ("_sse4.c", &["-msse4.1"]),
        ("_avx.c", &["-mavx"]),
        ("_avx2.c", &["-mavx2"]),
        (
            "_avx512.c",
            &[
                "-mavx512f",
                "-mavx512cd",
                "-mavx512bw",
                "-mavx512dq",
                "-mavx512vl",
            ],
        ),
    ];
    RULES
        .iter()
        .find(|(suffix, _)| file.ends_with(suffix))
        .map_or(&[], |(_, flags)| flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pinned_changelog_passes_and_another_release_fails() {
        let ours = "2026-08-07 v1.17.0 \"Yellowbilled Duck\"\n  This release ...\n";
        assert_eq!(changelog_version(ours), Some("1.17.0"));
        assert!(check(ours).is_ok());
        let next = "2027-01-01 v1.18.0 \"Next\"\n";
        let e = check(next).unwrap_err();
        assert!(e.contains("1.18.0") && e.contains("gen-vpx-config"), "{e}");
        assert!(check("").is_err());
    }

    #[test]
    fn intrinsics_files_get_their_flags() {
        assert_eq!(intrinsics_flags("vpx_dsp/x86/inv_txfm_sse2.c"), &["-msse2"]);
        assert_eq!(
            intrinsics_flags("vpx_dsp/x86/highbd_idct4x4_add_sse4.c"),
            &["-msse4.1"]
        );
        assert_eq!(
            intrinsics_flags("vpx_dsp/x86/loopfilter_avx2.c"),
            &["-mavx2"]
        );
        assert_eq!(intrinsics_flags("vpx_dsp/x86/x_avx512.c").len(), 5);
        assert!(intrinsics_flags("vp9/decoder/vp9_decoder.c").is_empty());
        assert!(intrinsics_flags("vpx_dsp/arm/loopfilter_neon.c").is_empty());
    }

    /// Every committed configuration lists sources that exist in the submodule (when it is
    /// checked out) and only C, nasm and `.S` files.
    #[test]
    fn committed_source_lists_name_existing_files() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let vpx = root.join("../../third_party/libvpx");
        for t in TARGETS {
            let list = std::fs::read_to_string(root.join("config").join(t).join("sources.txt"))
                .unwrap_or_else(|e| panic!("{t}: {e}"));
            let files = sources(&list);
            assert!(files.len() > 40, "{t}: {} files", files.len());
            for f in files {
                assert!(
                    f.ends_with(".c") || f.ends_with(".asm") || f.ends_with(".S"),
                    "{t}: {f}"
                );
                assert!(!f.contains("vp8/") && !f.contains("/encoder/"), "{t}: {f}");
                if f != "vpx_config.c" && vpx.join("CHANGELOG").exists() {
                    assert!(vpx.join(f).exists(), "{t}: {f} is not in the submodule");
                }
            }
            for h in [
                "vpx_config.h",
                "vpx_config.c",
                "vpx_dsp_rtcd.h",
                "vp9_rtcd.h",
                "vpx_scale_rtcd.h",
            ] {
                assert!(root.join("config").join(t).join(h).exists(), "{t}: {h}");
            }
        }
    }
}

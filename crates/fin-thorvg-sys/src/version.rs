//! Which thorvg `third_party/thorvg` holds, and the exact source lists this crate compiles (6D
//! plan Decisions 15 and 28). Shared by `build.rs` (which refuses any other release) and the
//! crate's unit tests, so the check itself is tested.
//!
//! The release is recognised by the `version : '…'` of the top-level `meson.build`'s `project()`,
//! and each subdirectory's `meson.build` `source_file = [ … ]` list must equal the list below
//! exactly (headers included): moving the submodule, or a list that gains, loses or renames a
//! file, fails the build until the lists, their licences, `third_party/native.json` and the
//! notices are re-checked. The `config.h` defines `build.rs` writes must still be the names
//! thorvg's `meson.build` sets.

/// The thorvg release `third_party/thorvg` is pinned to (tag `v1.1.3`).
pub const VERSION: &str = "1.1.3";

/// `src/common/meson.build`.
pub const COMMON: &[&str] = &[
    "tvgArray.h",
    "tvgCommon.h",
    "tvgColor.h",
    "tvgCompressor.h",
    "tvgInlist.h",
    "tvgLock.h",
    "tvgMap.h",
    "tvgMath.h",
    "tvgStr.h",
    "tvgCompressor.cpp",
    "tvgMath.cpp",
    "tvgStr.cpp",
];

/// `src/renderer/meson.build`.
pub const RENDERER: &[&str] = &[
    "tvgAnimation.h",
    "tvgCanvas.h",
    "tvgFill.h",
    "tvgLoader.h",
    "tvgLoaderMgr.h",
    "tvgPicture.h",
    "tvgRender.h",
    "tvgAccessor.h",
    "tvgSaveModule.h",
    "tvgScene.h",
    "tvgShape.h",
    "tvgTaskScheduler.h",
    "tvgText.h",
    "tvgAccessor.cpp",
    "tvgAnimation.cpp",
    "tvgCanvas.cpp",
    "tvgFill.cpp",
    "tvgInitializer.cpp",
    "tvgLoaderMgr.cpp",
    "tvgPaint.cpp",
    "tvgPicture.cpp",
    "tvgRender.cpp",
    "tvgSaver.cpp",
    "tvgScene.cpp",
    "tvgShape.cpp",
    "tvgTaskScheduler.cpp",
    "tvgText.cpp",
];

/// `src/renderer/cpu_engine/meson.build` (the software engine; its separate SIMD library,
/// `tvgSwRasterSimd.cpp`, is not in this list and not compiled).
pub const CPU_ENGINE: &[&str] = &[
    "tvgSwCommon.h",
    "tvgSwRasterCore.h",
    "tvgSwRasterTexmap.h",
    "tvgSwRenderer.h",
    "tvgSwBlendOp.cpp",
    "tvgSwFill.cpp",
    "tvgSwImage.cpp",
    "tvgSwMemPool.cpp",
    "tvgSwPostEffect.cpp",
    "tvgSwRaster.cpp",
    "tvgSwRasterCore.cpp",
    "tvgSwRenderer.cpp",
    "tvgSwRle.cpp",
    "tvgSwShape.cpp",
    "tvgSwStroke.cpp",
    "tvgSwUtil.cpp",
];

/// `src/loaders/lottie/meson.build` (RapidJSON is header-only, under `rapidjson/`; the
/// `jerryscript/` subdirectory is never compiled).
pub const LOTTIE: &[&str] = &[
    "tvgLottieBuilder.h",
    "tvgLottieCommon.h",
    "tvgLottieExpressions.h",
    "tvgLottieInterpolator.h",
    "tvgLottieLoader.h",
    "tvgLottieModel.h",
    "tvgLottieModifier.h",
    "tvgLottieParser.h",
    "tvgLottieParserHandler.h",
    "tvgLottieProperty.h",
    "tvgLottieRenderPooler.h",
    "tvgLottieTween.h",
    "tvgLottieAnimation.cpp",
    "tvgLottieBuilder.cpp",
    "tvgLottieExpressions.cpp",
    "tvgLottieInterpolator.cpp",
    "tvgLottieLoader.cpp",
    "tvgLottieModel.cpp",
    "tvgLottieModifier.cpp",
    "tvgLottieParserHandler.cpp",
    "tvgLottieParser.cpp",
    "tvgLottieProperty.cpp",
];

/// `src/loaders/png/meson.build` (LodePNG, Zlib).
pub const PNG: &[&str] = &[
    "tvgLodePng.h",
    "tvgPngLoader.h",
    "tvgLodePng.cpp",
    "tvgLodePngUtil.cpp",
    "tvgPngLoader.cpp",
];

/// `src/loaders/jpg/meson.build` (jpgd, public domain).
pub const JPG: &[&str] = &[
    "tvgJpgd.h",
    "tvgJpgLoader.h",
    "tvgJpgd.cpp",
    "tvgJpgLoader.cpp",
];

/// `src/loaders/raw/meson.build` (raw pixel pictures; always built by thorvg's meson).
pub const RAW: &[&str] = &["tvgRawLoader.h", "tvgRawLoader.cpp"];

/// `src/bindings/capi/meson.build`.
pub const CAPI: &[&str] = &["tvgCapi.cpp"];

/// Every directory compiled, relative to the submodule, with the list its `meson.build` must
/// hold. `build.rs` compiles the `.cpp` files and puts each directory on the include path.
pub const LISTS: &[(&str, &[&str])] = &[
    ("src/common", COMMON),
    ("src/renderer", RENDERER),
    ("src/renderer/cpu_engine", CPU_ENGINE),
    ("src/loaders/lottie", LOTTIE),
    ("src/loaders/png", PNG),
    ("src/loaders/jpg", JPG),
    ("src/loaders/raw", RAW),
    ("src/bindings/capi", CAPI),
];

/// The `config.h` defines `build.rs` sets (each to 1), as named by the top-level `meson.build`.
pub const DEFINES: &[&str] = &[
    "THORVG_CPU_ENGINE_SUPPORT",
    "THORVG_LOTTIE_LOADER_SUPPORT",
    "THORVG_PNG_LOADER_SUPPORT",
    "THORVG_JPG_LOADER_SUPPORT",
    "THORVG_CAPI_BINDING_SUPPORT",
];

/// Defines that must stay unset, as named by thorvg's `meson.build` files: expressions
/// (JerryScript), the task scheduler's threads, SIMD, OpenMP, partial rendering, file I/O and
/// logging. Checked so a rename upstream cannot leave a feature on under a new name unnoticed.
pub const UNSET: &[(&str, &str)] = &[
    ("meson.build", "THORVG_LOTTIE_EXPRESSIONS_SUPPORT"),
    ("meson.build", "THORVG_THREAD_SUPPORT"),
    ("meson.build", "THORVG_OPENMP_SUPPORT"),
    ("meson.build", "THORVG_PARTIAL_RENDER_SUPPORT"),
    ("meson.build", "THORVG_FILE_IO_SUPPORT"),
    ("meson.build", "THORVG_LOG_ENABLED"),
    ("src/renderer/cpu_engine/meson.build", "THORVG_AVX_SUPPORT"),
    ("src/renderer/cpu_engine/meson.build", "THORVG_NEON_SUPPORT"),
];

/// The quoted entries of `source_file = [ … ]` in a `meson.build` text.
pub fn meson_list(meson: &str) -> Option<Vec<String>> {
    let start = meson.find("source_file = [")? + "source_file = [".len();
    let body = &meson[start..start + meson[start..].find(']')?];
    Some(
        body.split(',')
            .map(|s| s.trim().trim_matches('\'').to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

/// The `version : '…'` of the `project()` call in the top-level `meson.build`.
fn project_version(meson: &str) -> Option<&str> {
    let p = meson.find("project(")?;
    let rest = &meson[p..];
    let v = rest.find("version")?;
    let rest = rest[v + "version".len()..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let rest = rest.strip_prefix('\'')?;
    Some(&rest[..rest.find('\'')?])
}

/// `Ok` when `read(path)` (relative to the submodule) is thorvg [`VERSION`]: the top-level
/// `meson.build` names it and sets every [`DEFINES`] and [`UNSET`] name, and every
/// `<dir>/meson.build` of [`LISTS`] holds exactly its list. The error says what differs.
pub fn check(read: impl Fn(&str) -> Option<String>) -> Result<(), String> {
    let top = read("meson.build").ok_or("third_party/thorvg/meson.build is missing")?;
    match project_version(&top) {
        Some(v) if v == VERSION => {}
        got => {
            return Err(format!(
                "third_party/thorvg is not thorvg {VERSION}: meson.build's project version is {got:?}"
            ));
        }
    }
    for name in DEFINES {
        if !top.contains(&format!("'{name}'")) {
            return Err(format!(
                "thorvg's meson.build no longer sets {name}: re-check build.rs's config.h"
            ));
        }
    }
    for (file, name) in UNSET {
        let text = read(file).ok_or_else(|| format!("third_party/thorvg/{file} is missing"))?;
        if !text.contains(&format!("'{name}'")) {
            return Err(format!(
                "thorvg's {file} no longer names {name}: re-check what build.rs leaves unset"
            ));
        }
    }
    for (dir, want) in LISTS {
        let file = format!("{dir}/meson.build");
        let text = read(&file).ok_or_else(|| format!("third_party/thorvg/{file} is missing"))?;
        let got = meson_list(&text).ok_or_else(|| format!("{file} has no source_file list"))?;
        if got != *want {
            return Err(format!(
                "{file} source_file differs from fin-thorvg-sys's list: re-check build.rs's source \
                 lists and their licences against thorvg and update VERSION, third_party/native.json \
                 and the notices (got {got:?})"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A submodule tree that passes: the lists written back as meson would hold them.
    fn tree() -> BTreeMap<String, String> {
        let mut t = BTreeMap::new();
        let mut top = format!(
            "project('thorvg',\n        'cpp',\n        version : '{VERSION}',\n        license : 'MIT')\n"
        );
        for (f, n) in UNSET
            .iter()
            .copied()
            .chain(DEFINES.iter().map(|n| ("meson.build", *n)))
        {
            let line = format!("config_h.set10('{n}', true)\n");
            if f == "meson.build" {
                top.push_str(&line);
            } else {
                t.entry(f.to_string())
                    .or_insert_with(String::new)
                    .push_str(&line);
            }
        }
        t.insert("meson.build".into(), top);
        for (dir, list) in LISTS {
            let body: Vec<String> = list.iter().map(|f| format!("   '{f}'")).collect();
            let text = format!(
                "x = 1\nsource_file = [\n{}\n]\n\ny = declare_dependency()\n",
                body.join(",\n")
            );
            t.entry(format!("{dir}/meson.build"))
                .or_insert_with(String::new)
                .push_str(&text);
        }
        t
    }

    fn reader(t: &BTreeMap<String, String>) -> impl Fn(&str) -> Option<String> + '_ {
        |f| t.get(f).cloned()
    }

    #[test]
    fn thorvg_right_version_accepted() {
        assert_eq!(check(reader(&tree())), Ok(()));
    }

    #[test]
    fn thorvg_wrong_version_refused_by_build() {
        let mut t = tree();
        let top = t["meson.build"].replace("'1.1.3'", "'1.1.4'");
        t.insert("meson.build".into(), top);
        let e = check(reader(&t)).unwrap_err();
        assert!(e.contains("not thorvg 1.1.3") && e.contains("1.1.4"), "{e}");
        t.remove("meson.build");
        assert!(check(reader(&t)).unwrap_err().contains("missing"));
    }

    #[test]
    fn a_changed_source_list_is_refused() {
        for (from, to) in [
            ("'tvgSwRle.cpp'", "'tvgSwRle2.cpp'"),
            ("'tvgSwRle.cpp'", "'tvgSwRle.cpp',\n'tvgSwNew.cpp'"),
        ] {
            let mut t = tree();
            let f = "src/renderer/cpu_engine/meson.build";
            let text = t[f].replace(from, to);
            t.insert(f.into(), text);
            let e = check(reader(&t)).unwrap_err();
            assert!(
                e.contains("cpu_engine/meson.build source_file differs"),
                "{e}"
            );
        }
        let mut t = tree();
        t.remove("src/loaders/jpg/meson.build");
        assert!(
            check(reader(&t))
                .unwrap_err()
                .contains("jpg/meson.build is missing")
        );
    }

    #[test]
    fn a_renamed_define_is_refused() {
        let mut t = tree();
        let top =
            t["meson.build"].replace("THORVG_LOTTIE_EXPRESSIONS_SUPPORT", "THORVG_LOTTIE_EXP");
        t.insert("meson.build".into(), top);
        assert!(
            check(reader(&t))
                .unwrap_err()
                .contains("THORVG_LOTTIE_EXPRESSIONS_SUPPORT")
        );
        let mut t = tree();
        let top = t["meson.build"].replace("THORVG_PNG_LOADER_SUPPORT", "THORVG_PNG_SUPPORT");
        t.insert("meson.build".into(), top);
        assert!(
            check(reader(&t))
                .unwrap_err()
                .contains("THORVG_PNG_LOADER_SUPPORT")
        );
    }

    #[test]
    fn meson_list_reads_the_first_source_file_block() {
        let text = "source_file = [\n   'a.h',\n   'b.cpp'\n]\nother = ['c']\n";
        assert_eq!(meson_list(text), Some(vec!["a.h".into(), "b.cpp".into()]));
        assert_eq!(meson_list("nothing"), None);
    }

    /// The pinned submodule itself passes (the build ran this check too).
    #[test]
    fn the_submodule_is_the_pinned_release() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../third_party/thorvg/");
        let read = |f: &str| std::fs::read_to_string(format!("{root}{f}")).ok();
        assert_eq!(check(read), Ok(()));
    }
}

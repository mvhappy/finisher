//! Data files shipped with the crate (`data/<os>/`), parsed here so every list has one reader.

use fin_core::events::payloads::agent::Harness;

use crate::policy::{Os, Profile};

const TOOLCHAIN_LINUX: &str = include_str!("../data/linux/toolchain-base.txt");
const TOOLCHAIN_MACOS: &str = include_str!("../data/macos/toolchain-base.txt");
const TOOLCHAIN_WINDOWS: &str = include_str!("../data/windows/toolchain-base.txt");
const PLUGIN_SYSTEM_LINUX: &str = include_str!("../data/linux/plugin-system.txt");
const PLUGIN_SYSTEM_MACOS: &str = include_str!("../data/macos/plugin-system.txt");
const PLUGIN_SYSTEM_WINDOWS: &str = include_str!("../data/windows/plugin-system.txt");
const HOME_LINUX: &str = include_str!("../data/linux/toolchain-home.txt");
const ROOTS_LINUX: &str = include_str!("../data/linux/toolchain-roots.txt");
const HOME_MACOS: &str = include_str!("../data/macos/toolchain-home.txt");
const ROOTS_MACOS: &str = include_str!("../data/macos/toolchain-roots.txt");
const CLAUDE_LINUX: &str = include_str!("../data/linux/toolchain-claudeCode.txt");
const CLAUDE_MACOS: &str = include_str!("../data/macos/toolchain-claudeCode.txt");
const CLAUDE_WINDOWS: &str = include_str!("../data/windows/toolchain-claudeCode.txt");
const GIT_CONFIG: &str = include_str!("../data/linux/git-config");
const MACH_AGENT: &str = include_str!("../data/macos/mach-agent.txt");
const MACH_HOOK: &str = include_str!("../data/macos/mach-hook.txt");
const MACH_WORKER: &str = include_str!("../data/macos/mach-worker.txt");
const MACH_PLUGIN: &str = include_str!("../data/macos/mach-plugin.txt");

/// One entry per line; `#` starts a comment.
fn entries(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
}

/// The macOS `mach-lookup` allow-list of `profile` (spec §8.2; spike S9 B6): the services a
/// process of the profile may look up, everything else denied. Empty on other OSes.
pub fn mach(os: Os, profile: Profile) -> Vec<String> {
    if os != Os::Macos {
        return Vec::new();
    }
    let text = match profile {
        Profile::Agent => MACH_AGENT,
        Profile::Hook => MACH_HOOK,
        Profile::Worker => MACH_WORKER,
        Profile::Plugin => MACH_PLUGIN,
    };
    entries(text).map(str::to_owned).collect()
}

/// The session's git configuration (spec §8.3 validation list): the file `GIT_CONFIG_GLOBAL`
/// names, with `GIT_CONFIG_NOSYSTEM=1`. No fsmonitor (a daemon, and a program named by
/// repository configuration), no credential helper (credential-cache is a daemon on a Unix
/// socket), no signing (gpg-agent is one too).
pub fn session_git_config() -> &'static str {
    GIT_CONFIG
}

/// The base toolchain read list of `os` (spec §8.1 item 1): one absolute path per line;
/// `#` starts a comment. Windows entries may start with `%SystemRoot%` or `%ProgramFiles%`,
/// which the caller expands. Each file's header names its source (spike S9, plan 7C Task 0).
pub fn toolchain_base(os: Os) -> Vec<&'static str> {
    let text = match os {
        Os::Linux => TOOLCHAIN_LINUX,
        Os::Macos => TOOLCHAIN_MACOS,
        Os::Windows => TOOLCHAIN_WINDOWS,
    };
    entries(text).collect()
}

/// The user's own toolchain roots under the home on `os`, relative to it, `/`-separated
/// (`data/<os>/toolchain-home.txt`; owner answer O11, spec 7 §8.6.5). Linux and macOS have one;
/// Windows gets its own with its row.
pub fn toolchain_home(os: Os) -> Vec<&'static str> {
    match os {
        Os::Linux => entries(HOME_LINUX).collect(),
        Os::Macos => entries(HOME_MACOS).collect(),
        Os::Windows => Vec::new(),
    }
}

/// The install roots of toolchain managers on `os` (`data/linux/toolchain-roots.txt`; spec 7
/// §8.6.5): `~/…` under the home, else absolute. Each is granted whole when a login `PATH` entry
/// lies in it (`profile::user_toolchains`). Linux and macOS, as the home list.
pub fn toolchain_roots(os: Os) -> Vec<&'static str> {
    match os {
        Os::Linux => entries(ROOTS_LINUX).collect(),
        Os::Macos => entries(ROOTS_MACOS).collect(),
        Os::Windows => Vec::new(),
    }
}

/// The read list of `harness`'s own CLI on `os`, on top of [`toolchain_base`] (plan 7D Decision 6
/// and Task 14): one absolute path per line, each file's header naming its evidence. Only Claude
/// Code has one (empty on macOS and Windows until 7D Task 18 records a start there). The CLI's
/// install tree is never in it: it moves with the person's install, so the adapter passes it
/// as the process's `extraRead`. `profile::agent` adds this list to the policy's reads.
pub fn toolchain_harness(os: Os, harness: Harness) -> Vec<&'static str> {
    if harness != Harness::ClaudeCode {
        return Vec::new();
    }
    let text = match os {
        Os::Linux => CLAUDE_LINUX,
        Os::Macos => CLAUDE_MACOS,
        Os::Windows => CLAUDE_WINDOWS,
    };
    entries(text).collect()
}

/// [`toolchain_base`] of Windows with its leading `%SystemRoot%` or `%ProgramFiles%` expanded
/// by `var` (the environment, case-insensitive names; pure, so tested on every OS). An entry
/// whose variable is unset, or that is not a drive path (`X:\…`) once expanded, is dropped:
/// a toolchain root is never granted by a relative or unexpanded name (Task 10 review B1).
pub fn toolchain_base_windows(var: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    toolchain_base(Os::Windows)
        .into_iter()
        .filter_map(|e| expand_windows(e, var))
        .collect()
}

/// [`toolchain_base_windows`] from this process's environment, entries that do not exist
/// dropped (`%ProgramFiles%\PowerShell` where PowerShell 7 is not installed).
#[cfg(windows)]
pub fn toolchain_base_present() -> Vec<String> {
    toolchain_base_windows(&|n| std::env::var(n).ok())
        .into_iter()
        .filter(|p| std::path::Path::new(p).exists())
        .collect()
}

fn expand_windows(entry: &str, var: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let out = match entry.strip_prefix('%') {
        Some(rest) => {
            let (name, tail) = rest.split_once('%')?;
            let value = var(name)?;
            format!("{}{tail}", value.trim_end_matches(['\\', '/']))
        }
        None => entry.to_owned(),
    };
    let b = out.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    (drive && !out.contains('%') && !out.contains('/')).then_some(out)
}

/// [`toolchain_base`] as a policy takes it (Unix): each entry's links resolved, entries that do
/// not exist dropped, entries inside another dropped, sorted. On a merged-`/usr` host `/bin`
/// becomes `/usr/bin`, which is already listed. On macOS a link entry in a canonical directory
/// is also kept as itself.
#[cfg(unix)]
pub fn toolchain_base_resolved(os: Os) -> Vec<std::path::PathBuf> {
    resolved(os, toolchain_base(os))
}

/// The system read roots of the `plugin` profile on `os` (spec 8 §16.1 "system libraries";
/// plan 7C Task 16, decision A): `data/<os>/plugin-system.txt`, one absolute path per line.
/// Narrower than [`toolchain_base`]: libraries and the loader's files, no tools.
pub fn plugin_system(os: Os) -> Vec<&'static str> {
    let text = match os {
        Os::Linux => PLUGIN_SYSTEM_LINUX,
        Os::Macos => PLUGIN_SYSTEM_MACOS,
        Os::Windows => PLUGIN_SYSTEM_WINDOWS,
    };
    entries(text).collect()
}

/// Directories no entry of [`plugin_system`] may resolve to, whatever its spelling: a loader
/// or library entry that is a link to one of these (Arch's `/lib64` and `/usr/lib64` are
/// `/usr/lib`) is dropped, never granted (the review of plan 7C Task 16: `/usr/lib` also holds
/// tools, package-manager helpers and `/usr/lib/credstore`).
pub const PLUGIN_SYSTEM_TOO_BROAD: &[&str] =
    &["/", "/usr", "/usr/lib", "/lib", "/etc", "/usr/share"];

/// [`plugin_system`] resolved as [`toolchain_base_resolved`] resolves its list, without any
/// entry that resolves to one of [`PLUGIN_SYSTEM_TOO_BROAD`]; empty on Windows (the container
/// reads `%SystemRoot%` by its default ACLs).
pub fn plugin_system_resolved(os: Os) -> Vec<std::path::PathBuf> {
    #[cfg(unix)]
    return plugin_system_with(os, &|p| std::fs::canonicalize(p).ok());
    #[cfg(not(unix))]
    {
        let _ = os;
        Vec::new()
    }
}

/// [`plugin_system_resolved`] with `canonical` standing for the file system (tests simulate
/// other hosts' layouts with it).
pub fn plugin_system_with(
    os: Os,
    canonical: &dyn Fn(&std::path::Path) -> Option<std::path::PathBuf>,
) -> Vec<std::path::PathBuf> {
    let broad = |p: &std::path::Path| {
        PLUGIN_SYSTEM_TOO_BROAD
            .iter()
            .any(|b| p == std::path::Path::new(b))
    };
    resolved_with(os, plugin_system(os), canonical, &|p| !broad(p))
}

#[cfg(unix)]
fn resolved(os: Os, list: Vec<&'static str>) -> Vec<std::path::PathBuf> {
    resolved_with(os, list, &|p| std::fs::canonicalize(p).ok(), &|_| true)
}

/// Each entry's links resolved by `canonical`, entries that do not exist or that `keep`
/// refuses dropped (before nesting is judged, so a refused parent hides nothing), entries
/// inside another dropped, sorted.
fn resolved_with(
    os: Os,
    list: Vec<&'static str>,
    canonical: &dyn Fn(&std::path::Path) -> Option<std::path::PathBuf>,
    keep: &dyn Fn(&std::path::Path) -> bool,
) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = Vec::new();
    for p in list {
        let p = std::path::Path::new(p);
        let Some(real) = canonical(p) else {
            continue;
        };
        // macOS: a link entry is kept as well as its target (Seatbelt grants the link itself
        // only; `/bin/sh` reads `/private/var/select/sh`). Its directory must be canonical.
        let parent_real = p.parent().and_then(canonical);
        if os == Os::Macos && real != p && parent_real.as_deref() == p.parent() && keep(p) {
            out.push(p.to_path_buf());
        }
        if keep(&real) {
            out.push(real);
        }
    }
    out.sort();
    out.dedup();
    let all = out.clone();
    out.retain(|p| !all.iter().any(|q| q != p && p.starts_with(q)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host layout: `links` maps a path prefix to its target; `exists` lists real paths.
    fn layout<'a>(
        links: &'a [(&'a str, &'a str)],
        exists: &'a [&'a str],
    ) -> impl Fn(&std::path::Path) -> Option<std::path::PathBuf> + 'a {
        move |p| {
            let mut s = p.to_string_lossy().into_owned();
            for (from, to) in links {
                if s == *from || s.starts_with(&format!("{from}/")) {
                    s = format!("{to}{}", &s[from.len()..]);
                }
            }
            exists
                .iter()
                .any(|e| s == *e || e.starts_with(&format!("{s}/")))
                .then(|| std::path::PathBuf::from(s))
        }
    }

    #[test]
    fn the_plugin_system_roots_never_widen_to_usr_lib_on_any_layout() {
        use std::path::PathBuf;
        let p = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        let tail = [
            "/etc/ld.so.cache",
            "/etc/localtime",
            "/etc/ssl/openssl.cnf",
            "/usr/share/zoneinfo",
        ];
        let with_tail = |v: &[&'static str]| {
            let mut all = v.to_vec();
            all.extend(tail);
            all
        };
        // Arch: `/lib64`, `/usr/lib64` and `/lib` are `/usr/lib`, where the libraries are. The
        // loader file is granted; `/usr/lib` itself never is (such a host's plugins cannot
        // start confined: a residual, not a widening).
        let arch_links = [
            ("/lib64", "/usr/lib"),
            ("/usr/lib64", "/usr/lib"),
            ("/lib", "/usr/lib"),
        ];
        let arch = with_tail(&["/usr/lib/ld-linux-x86-64.so.2", "/usr/lib/libc.so.6"]);
        let got = plugin_system_with(Os::Linux, &layout(&arch_links, &arch));
        assert!(
            !got.iter().any(|g| g == std::path::Path::new("/usr/lib")),
            "{got:?}"
        );
        assert!(
            got.contains(&PathBuf::from("/usr/lib/ld-linux-x86-64.so.2")),
            "{got:?}"
        );
        // Fedora aarch64: the loader in `/usr/lib` (through `/lib`), the libraries in `/usr/lib64`.
        let fedora_links = [("/lib64", "/usr/lib64"), ("/lib", "/usr/lib")];
        let fedora = with_tail(&["/usr/lib/ld-linux-aarch64.so.1", "/usr/lib64/libc.so.6"]);
        let got = plugin_system_with(Os::Linux, &layout(&fedora_links, &fedora));
        assert_eq!(
            got,
            p(&[
                "/etc/ld.so.cache",
                "/etc/localtime",
                "/etc/ssl/openssl.cnf",
                "/usr/lib/ld-linux-aarch64.so.1",
                "/usr/lib64",
                "/usr/share/zoneinfo",
            ])
        );
        // Debian with a split `/usr`: the loader and libc under `/lib/<triplet>`.
        let split = with_tail(&[
            "/lib/x86_64-linux-gnu/libc.so.6",
            "/lib64/ld-linux-x86-64.so.2",
            "/usr/lib/x86_64-linux-gnu/libstdc++.so.6",
        ]);
        let got = plugin_system_with(Os::Linux, &layout(&[], &split));
        for want in [
            "/lib/x86_64-linux-gnu",
            "/lib64",
            "/usr/lib/x86_64-linux-gnu",
        ] {
            assert!(got.contains(&PathBuf::from(want)), "{want}: {got:?}");
        }
        // Every layout: nothing too broad, ever.
        for got in [
            plugin_system_with(Os::Linux, &layout(&arch_links, &arch)),
            plugin_system_with(Os::Linux, &layout(&fedora_links, &fedora)),
            plugin_system_with(Os::Linux, &layout(&[], &split)),
        ] {
            for b in PLUGIN_SYSTEM_TOO_BROAD {
                assert!(!got.contains(&PathBuf::from(b)), "{b}: {got:?}");
            }
        }
    }

    #[test]
    fn the_plugin_system_list_holds_libraries_not_tools() {
        // Library directories only: never all of `/usr/lib` or `/lib` (tools, package-manager
        // helpers, `/usr/lib/credstore`), no tool directory, no network files.
        let list = plugin_system(Os::Linux);
        assert!(!list.is_empty());
        for p in &list {
            assert!(
                !p.ends_with("/bin")
                    && !["/usr/lib", "/lib"].contains(p)
                    && !p.starts_with("/proc"),
                "{p}"
            );
            assert!(
                !["/etc/passwd", "/etc/hosts", "/etc/resolv.conf"].contains(p),
                "{p}"
            );
        }
        // macOS: the Seatbelt base covers system code; Windows: the container's default ACLs.
        assert!(plugin_system(Os::Macos).is_empty());
        assert!(plugin_system(Os::Windows).is_empty());
    }

    #[test]
    fn every_entry_is_absolute_for_its_os() {
        for p in toolchain_base(Os::Linux)
            .into_iter()
            .chain(toolchain_base(Os::Macos))
            .chain(plugin_system(Os::Linux))
            .chain(plugin_system(Os::Macos))
        {
            assert!(
                p.starts_with('/') && !p.ends_with('/') && !p.contains("//") && !p.contains("/."),
                "{p}"
            );
        }
        for p in toolchain_base(Os::Windows) {
            assert!(
                p.starts_with('%') || p.as_bytes().get(1) == Some(&b':'),
                "{p}"
            );
        }
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            assert!(!toolchain_base(os).is_empty(), "{os:?}");
        }
    }

    #[test]
    fn windows_entries_are_expanded_or_dropped() {
        let env = |n: &str| match n.to_ascii_uppercase().as_str() {
            "SYSTEMROOT" => Some(r"C:\Windows".to_owned()),
            "PROGRAMFILES" => Some(r"C:\Program Files\".to_owned()),
            _ => None,
        };
        let list = toolchain_base_windows(&env);
        assert!(
            list.contains(&r"C:\Windows\System32".to_owned()),
            "{list:?}"
        );
        assert!(
            list.contains(&r"C:\Program Files\Git".to_owned()),
            "{list:?}"
        );
        assert_eq!(list.len(), toolchain_base(Os::Windows).len());
        assert!(list.iter().all(|p| !p.contains('%')), "{list:?}");
        // Unset, or not a drive path once expanded: dropped.
        assert!(toolchain_base_windows(&|_| None).is_empty());
        assert!(toolchain_base_windows(&|_| Some("relative".into())).is_empty());
        assert_eq!(
            expand_windows(r"D:\tools", &|_| None).as_deref(),
            Some(r"D:\tools")
        );
    }

    #[test]
    fn the_macos_toolchain_leaves_homebrews_data_and_configuration_out() {
        let list = toolchain_base(Os::Macos);
        for data in [
            "/usr/local/var",
            "/usr/local/etc",
            "/opt/homebrew/var",
            "/opt/homebrew/etc",
        ] {
            assert!(
                !list.iter().any(|e| data.starts_with(e)),
                "{data} is covered by the list"
            );
        }
    }

    #[test]
    fn mach_lists_are_macos_only_and_never_name_the_forbidden_services() {
        assert!(mach(Os::Macos, Profile::Agent).contains(&"com.apple.cfprefsd.daemon".into()));
        assert!(mach(Os::Macos, Profile::Hook).is_empty());
        assert!(mach(Os::Macos, Profile::Plugin).is_empty());
        let forbidden = [
            "com.apple.SecurityServer",
            "com.apple.securityd",
            "com.apple.lsd",
            "com.apple.coreservices",
            "com.apple.CoreServices",
            "com.apple.windowserver",
            "com.apple.tccd",
            "com.apple.pboard",
            "com.apple.FSEvents",
        ];
        for p in Profile::ALL {
            assert!(mach(Os::Linux, p).is_empty() && mach(Os::Windows, p).is_empty());
            for name in mach(Os::Macos, p) {
                assert!(
                    !forbidden.iter().any(|f| name.starts_with(f)),
                    "{p:?}: {name}"
                );
            }
        }
    }
}

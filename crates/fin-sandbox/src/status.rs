//! Mechanism status (plan 7C Decisions 5, 12 and 23): what each profile gets on this host.
//!
//! - [`mechanism`] is the OS mechanism alone. Linux: the Landlock version query is the only
//!   source (`EPERM`, `ENOSYS`, `EOPNOTSUPP` → `Disabled {landlockDisabled}`, F2: run, warn;
//!   ABI < 3 → `Unavailable {need: "kernel ≥ 6.2"}`). macOS: Seatbelt, `Enforced` where
//!   `/usr/bin/sandbox-exec` is present (it is deprecated but shipped; its removal is the
//!   tracked risk of spec §22), else `Unavailable`. Windows: AppContainer, always
//!   `Enforced {appcontainer}`.
//! - [`status`] adds [`READY`]: a profile whose escape suite has not passed on this OS runs as
//!   before 7C (`Disabled {profileNotReady}`), unless the mechanism itself is disabled, which
//!   is the more useful warning (its fix is a boot parameter). Every profile is treated alike
//!   (plan 7C Task 7): the job host's `SandboxSpawner` is the only requester of the `worker`
//!   profile and applies it only once it is ready, so `status` and the spawner's
//!   `caps().profiles` agree.
//!
//! `Disabled` runs unconfined with persistent warnings; `Unavailable` refuses the start
//! (`SANDBOX_UNAVAILABLE {profile, os, need}`). There is no owner opt-out (owner decision
//! 2026-11-08).
//!
//! Test hook (`test-hooks` builds only): `FIN_TEST_SANDBOX_STATUS=disabled|unavailable|enforced`
//! replaces [`mechanism`]'s answer, and with it what [`crate::self_apply`] does.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use fin_core::events::payloads::UnconfinedReason as DisabledReason;
use fin_core::events::payloads::{SandboxOs, SandboxProfileName};

use crate::policy::{Os, Profile};

/// What a profile gets on this host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[schemars(rename = "SandboxMechanism")]
pub enum Mechanism {
    /// Applied, with what (`landlock abi 8`).
    Enforced { detail: String },
    /// Runs unconfined, with warnings (F2).
    Disabled { reason: DisabledReason },
    /// The start is refused: the host lacks `need`.
    Unavailable { need: String },
}

/// Every profile's status on this host (`sandboxStatus()` in fin-node).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SandboxStatus {
    pub os: SandboxOs,
    pub agent: Mechanism,
    pub hook: Mechanism,
    pub worker: Mechanism,
    pub plugin: Mechanism,
    /// Windows: whether the no-network WFP filter is there (#441).
    pub network: NetworkFilter,
}

/// Whether the no-network WFP filter (#441, `windows::wfp`) is installed on this host. Without
/// it a container without `internetClient` is still refused every connection, but can tell an
/// open port of the host from a closed one: `finisherd` warns `SANDBOX_NETWORK_UNFILTERED`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[schemars(rename = "SandboxNetworkFilter")]
pub enum NetworkFilter {
    Installed,
    Missing,
    /// The engine would not say (`reason`: its error).
    Unreadable {
        reason: String,
    },
    /// Not Windows.
    NotApplicable,
}

/// Whether `fin-sandbox-exec` can hide Unix sockets from `agent` and `hook` processes in a user
/// and mount namespace on this host (plan 7C Decision 26). Only the launcher binary can tell
/// (an AppArmor profile attaches to it by path), so `finisherd` asks it: `--probe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[schemars(rename = "SandboxNamespaces")]
pub enum Namespaces {
    Available,
    /// No namespace: the seccomp filter alone refuses Unix sockets (plan 7C Task 4); no warning.
    Unavailable {
        reason: String,
    },
    /// Not Linux.
    NotApplicable,
}

/// What `fin-sandbox-exec --probe` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SandboxLauncherProbe")]
pub struct LauncherProbe {
    pub namespaces: Namespaces,
}

/// The profiles that are the default on an OS, because their escape suite passes there
/// (Decision 5; Task 16 adds each row as the suites pass on the validation hosts), and are then
/// mandatory there:
/// - `plugin` on Linux: the escape suite and finisherd's plugin set pass with it on a kernel 7.0
///   host; the owner accepted that host alone, without a kernel 6.2–6.6 or Landlock-off run
///   (2026-11-22, #189).
/// - `plugin` on macOS: the same on macOS 27, which the owner accepted in place of the macOS 26
///   minimum (2026-11-22, #189).
/// - `plugin` on Windows 11: the escape suite and finisherd's plugin set pass with it, through the
///   ACL broker (2026-11-22, #444, #189).
/// - `worker` on Linux: the escape suite (32 denied, 0 uncontrolled), helpers mapped (Task 19),
///   finisherd's job tests and the confined media suites (lavapipe) pass with it; a worker with
///   no usable GPU driver renders in software. The owner accepted the missing NVIDIA and PCI GPU
///   rows as a residual (2026-11-23, #424, #506).
/// - `hook` on Linux: the escape suite passes, finisherd's hook, agent and sandbox tests and the
///   hooks e2e step pass with it, and a blocking hook starts within #190's p95 of 100 ms under
///   the launcher (64.2 ms; the namespace path is #547). Hooks are mandatory (owner, 2026-11-23,
///   #425).
/// - `agent` on Linux (2026-11-26, #551), once a confined session runs the user's toolchains
///   under the home (owner answer O11, `profile::user_toolchains`): with it in `READY` on a
///   kernel 7.0 host (Landlock, no unprivileged user namespace, `FIN_REQUIRE_LANDLOCK=1`),
///   `cargo test -p fin-sandbox --features test-hooks` (201 passed, the Linux escape cases among
///   them) and the e2e claude (manual and auto, both under the launcher), hooks and sandbox steps
///   pass; finisherd's agent, hook and sandbox tests (182 files) and `exports-pin`: 4,269 passed,
///   12 skipped, 2 failed outside the row (`agent-command-of`'s `analysis.get`, the branch's base
///   lacking 8C Task 20a; `agent-rpc`'s start codes where the pinned Codex is present, #792);
///   `agent-claude-auto`'s card wait timed out once in an earlier loaded run (#793), not here.
///   `pnpm sandbox:suite` on the merged tree (same host): agent 69 denied / 0 uncontrolled /
///   20 allowed / 2 skipped (user namespace) / 0 failed, hook 30/0/4/0/0, worker 32/0/3/0/0,
///   plugin 30/0/5/0/0; its OS suites (escape_common 6, escape_agent_linux 12,
///   escape_worker_linux 9, linux_landlock 12, namespace_linux 10, launcher 5, reaper_linux 6,
///   spawner_linux 7) all ok.
/// - `hook` on macOS: `pnpm sandbox:suite` 22 observed denials, 0 uncontrolled or failed, 7F Task
///   13's launcher cases (`FIN_REQUIRE_SANDBOX=1`), a `fin` hook under Seatbelt and the e2e hooks
///   scenario asserting the launcher, on macOS 27 (Apple silicon), which the owner accepted in place
///   of the macOS 26 minimum (2026-11-22, #189); a blocking hook starts within #190's p95 of
///   100 ms under the launcher (53.0 ms once it stopped walking a million descriptors).
/// - `agent` on macOS (2026-11-28, #189), once O11's macOS lists let a confined session run the
///   user's toolchains (`data/macos/toolchain-{home,roots}.txt`): with it in `READY` on macOS 27
///   (Apple M4, Seatbelt, `FIN_REQUIRE_SANDBOX=1`; last run on the re-check 3 head, host load
///   33-51), `cargo test -p fin-sandbox --features test-hooks` (167 passed, escape_common 6,
///   escape_macos 21) and the e2e claude (manual and auto, both under the launcher) and sandbox
///   steps pass; finisherd's agent, hook, sandbox, Claude and Codex tests (183 files): 4,204
///   passed, 154 skipped, 3 failed, none from the row: `agent-adopt-roots` (format 20 against
///   21) and two detection timing bounds under that load (`agent-claude-detect`'s
///   `garbled_version_is_protocol`, `agent-codex-detect`'s `failed_account_read_is_not_signed_in`).
///   The Landlock half of re-check 4 ran on a Linux 7.0 host (worker2, `FIN_REQUIRE_LANDLOCK=1`):
///   `cargo test -p fin-sandbox --features test-hooks` 213 passed, 0 failed, 2 ignored (the
///   real-CLI seccomp runs), escape_agent_linux 13 (a secret in the CLI home carved out),
///   secret_files 2, linux_landlock 12; the confined `agent-sandbox-toolchain.test.ts` 7/7.
///   `pnpm sandbox:suite`: agent 55 denied / 0 uncontrolled / 11 allowed / 25 skipped
///   (Linux-only) / 0 failed. Codex's own Seatbelt cannot nest in the profile, so its probe
///   answers `unavailable` there (AM-8's fallback), keyed by the sandbox mode.
/// - `worker` on macOS (2026-11-29, #189; owner option (b), #833 c13867), once VideoToolbox's and
///   AudioToolbox's services, a helper's files and per-job grants for warm workers were in: on
///   macOS 27 (Apple M4, `FIN_REQUIRE_SANDBOX=1`, load ~4-5) finisherd's job, media, warm, helper
///   and sandbox tests (90 files, 1,241 passed) and the e2e look, proxy, render, preview, listen,
///   layers, reel and sandbox scenarios passed with it. Since 2026-12-01 (7C Task 21, #876; spec 7
///   §25.4) a media worker takes its Metal pipelines from Finisher's own shader archive, granted
///   read-only (`fin_compositor::metal_archive`, recorded unconfined by `finisherd`), instead of
///   the user's Metal caches: the profile lost `com.apple.bsd.dirhelper` and read-write on
///   `com.apple.metal`, `com.apple.metalfe` and `com.apple.gpuarchiver`, which removed the
///   residual that a confined worker could write the caches the user's other apps read. A
///   confined cold two-frame `media.look` is p50/p95 96/100 ms with the archive against 82/87 ms
///   unconfined and 1,336/1,351 ms confined without it (20 runs each, CPU mostly idle, load
///   average ~3.5; with the user's caches it was 103/149 against 88/169 ms); #810's warm scrub (`FIN_STRICT_TIMING=1 pnpm
///   --filter @finisher/preview harness budgets`, load 8 falling to 5) p95 89.0 / 90.1 / 87.4 ms
///   (Chromium / Electron / open-codecs; 102.8 / 97.1 / 112.8 ms before), within §14's 120 ms.
///
/// Not in it on Windows 11 (#189, spec 7 §25.3): `worker`, until a confined media job can open
/// its files (#870); `agent`, by the owner's decision (2026-11-28; the restricted CLI tree is
/// defence in depth, not the boundary); `hook`, whose start under the AppContainer launcher misses
/// #190's p95 of 100 ms although its suites pass: a blocking hook's start (the fake `node` hook
/// through `runCommandHook`, 200 interleaved runs) was p95 167.5 ms on 2026-11-28 and, on
/// 2026-12-03, 229.5 ms at 54–76% CPU and 187.9 ms (p50 174.1 ms) at 17–23% CPU against 57 ms
/// direct: the launcher adds ~120–145 ms there.
pub const READY: &[(Profile, Os)] = &[
    (Profile::Plugin, Os::Linux),
    (Profile::Plugin, Os::Macos),
    (Profile::Plugin, Os::Windows),
    (Profile::Worker, Os::Linux),
    (Profile::Worker, Os::Macos),
    (Profile::Hook, Os::Linux),
    (Profile::Hook, Os::Macos),
    (Profile::Agent, Os::Linux),
    (Profile::Agent, Os::Macos),
];

/// The variable of the test hook (`test-hooks` builds only).
pub const TEST_ENV: &str = "FIN_TEST_SANDBOX_STATUS";
/// The test hook that replaces [`network`]'s answer (`test-hooks` builds only):
/// `FIN_TEST_SANDBOX_NETWORK=installed|missing`.
pub const TEST_NETWORK_ENV: &str = "FIN_TEST_SANDBOX_NETWORK";
/// The test hook that adds rows to [`READY`] for this OS (`test-hooks` builds only):
/// `FIN_TEST_SANDBOX_READY=worker,plugin`.
pub const TEST_READY_ENV: &str = "FIN_TEST_SANDBOX_READY";

/// [`READY`], with the test hook's rows in `test-hooks` builds.
pub fn ready() -> Vec<(Profile, Os)> {
    #[allow(unused_mut)]
    let mut rows = READY.to_vec();
    #[cfg(feature = "test-hooks")]
    if let Ok(v) = std::env::var(TEST_READY_ENV) {
        for name in v.split(',') {
            let p = match name.trim() {
                "agent" => Profile::Agent,
                "hook" => Profile::Hook,
                "worker" => Profile::Worker,
                "plugin" => Profile::Plugin,
                _ => continue,
            };
            rows.push((p, Os::current()));
        }
    }
    rows
}

/// The OS mechanism on this host, whatever the profile.
pub fn mechanism() -> Mechanism {
    #[cfg(feature = "test-hooks")]
    if let Some(m) = stubbed() {
        return m;
    }
    os_mechanism()
}

#[cfg(feature = "test-hooks")]
fn stubbed() -> Option<Mechanism> {
    match std::env::var(TEST_ENV).ok()?.as_str() {
        "disabled" => Some(Mechanism::Disabled {
            reason: DisabledReason::LandlockDisabled,
        }),
        "unavailable" => Some(Mechanism::Unavailable {
            need: format!("{} (stubbed)", NEED),
        }),
        "enforced" => Some(Mechanism::Enforced {
            detail: "stubbed".into(),
        }),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
const NEED: &str = crate::linux::landlock::NEED;
#[cfg(target_os = "macos")]
const NEED: &str = "Seatbelt (/usr/bin/sandbox-exec)";
// Only the test stub names a need elsewhere (Windows until Task 9).
#[cfg(all(
    not(any(target_os = "linux", target_os = "macos")),
    feature = "test-hooks"
))]
const NEED: &str = "an OS sandbox this build implements";

#[cfg(target_os = "linux")]
fn os_mechanism() -> Mechanism {
    use crate::linux::landlock::{MIN_ABI, Support, query};
    match query() {
        // Landlock and the seccomp filter (Decision 11) together; a host that has Landlock but
        // refuses seccomp filters cannot confine (fail closed), unlike F2's Landlock-off host.
        Support::Abi(a) if a.0 >= MIN_ABI => match crate::linux::seccomp::available() {
            Ok(()) => Mechanism::Enforced {
                detail: format!("landlock abi {}, seccomp", a.0),
            },
            Err(need) => Mechanism::Unavailable { need },
        },
        Support::Abi(_) => Mechanism::Unavailable { need: NEED.into() },
        Support::Disabled { .. } => Mechanism::Disabled {
            reason: DisabledReason::LandlockDisabled,
        },
        Support::Unknown { ret, errno } => Mechanism::Unavailable {
            need: format!("a Landlock version query that answers (returned {ret}, errno {errno})"),
        },
    }
}

/// AppContainer is part of every supported Windows (10 and 11): always enforced.
#[cfg(windows)]
fn os_mechanism() -> Mechanism {
    Mechanism::Enforced {
        detail: "appcontainer".into(),
    }
}

#[cfg(target_os = "macos")]
fn os_mechanism() -> Mechanism {
    seatbelt(std::path::Path::new(crate::macos::apply::SANDBOX_EXEC))
}

/// Seatbelt's status from `sandbox-exec`'s presence (a test points it at a missing file).
#[cfg(target_os = "macos")]
pub fn seatbelt(sandbox_exec: &std::path::Path) -> Mechanism {
    if sandbox_exec.is_file() {
        Mechanism::Enforced {
            detail: "seatbelt".into(),
        }
    } else {
        Mechanism::Unavailable { need: NEED.into() }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn os_mechanism() -> Mechanism {
    // No mechanism on this OS.
    Mechanism::Disabled {
        reason: DisabledReason::ProfileNotReady,
    }
}

/// What `profile` gets on this host.
pub fn status(profile: Profile) -> Mechanism {
    status_with(profile, mechanism(), &ready())
}

/// [`status`] for a given mechanism and table (pure, for tests).
pub fn status_with(profile: Profile, mechanism: Mechanism, ready: &[(Profile, Os)]) -> Mechanism {
    match mechanism {
        m @ Mechanism::Disabled { .. } => m,
        _ if !ready.contains(&(profile, Os::current())) => Mechanism::Disabled {
            reason: DisabledReason::ProfileNotReady,
        },
        m => m,
    }
}

/// Every profile's status.
pub fn all() -> SandboxStatus {
    let m = mechanism();
    let ready = ready();
    let s = |p| status_with(p, m.clone(), &ready);
    SandboxStatus {
        os: Os::current().into(),
        agent: s(Profile::Agent),
        hook: s(Profile::Hook),
        worker: s(Profile::Worker),
        plugin: s(Profile::Plugin),
        network: network(),
    }
}

/// [`NetworkFilter`] on this host (one engine read on Windows).
pub fn network() -> NetworkFilter {
    #[cfg(feature = "test-hooks")]
    match std::env::var(TEST_NETWORK_ENV).as_deref() {
        Ok("installed") => return NetworkFilter::Installed,
        Ok("missing") => return NetworkFilter::Missing,
        _ => {}
    }
    #[cfg(windows)]
    return match crate::windows::wfp::installed() {
        Ok(true) => NetworkFilter::Installed,
        Ok(false) => NetworkFilter::Missing,
        Err(e) => NetworkFilter::Unreadable {
            reason: e.to_string(),
        },
    };
    #[cfg(not(windows))]
    NetworkFilter::NotApplicable
}

impl From<Profile> for SandboxProfileName {
    fn from(p: Profile) -> Self {
        match p {
            Profile::Agent => SandboxProfileName::Agent,
            Profile::Hook => SandboxProfileName::Hook,
            Profile::Worker => SandboxProfileName::Worker,
            Profile::Plugin => SandboxProfileName::Plugin,
        }
    }
}

impl From<Os> for SandboxOs {
    fn from(o: Os) -> Self {
        match o {
            Os::Linux => SandboxOs::Linux,
            Os::Macos => SandboxOs::Macos,
            Os::Windows => SandboxOs::Windows,
        }
    }
}

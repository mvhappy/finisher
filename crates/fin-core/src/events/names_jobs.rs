//! The job engine's name tables (5C-1 plan, Decision 42), referenced from
//! [`super::names::TABLES`]. Drift tests in `fin-jobs` and `fin-workers` keep the registered
//! kinds and families inside them.

use serde::{Deserialize, Deserializer};

use super::class::Name;
use super::names::NameTable;
use super::names_jobs_gen::MEDIA_JOB_KINDS;

/// Job kinds: the hand-kept [`OTHER_JOB_KINDS`], then sub-project 6's media kinds
/// (`fin_media::jobs::kinds`, generated into `names_jobs_gen.rs`; `pnpm regen`). Its order is not
/// observable (a table is looked up by name).
pub static JOB_KINDS: NameTable = NameTable::new("JOB_KINDS", &JOB_KIND_ENTRIES);

const JOB_KIND_ENTRIES: [&str; OTHER_JOB_KINDS.len() + MEDIA_JOB_KINDS.len()] =
    concat(OTHER_JOB_KINDS, MEDIA_JOB_KINDS);

/// The job kinds no generated mirror holds: `test.*` (`test.stage` is the `library` family's
/// test kind), 5D's `library.*` and arch D40's `media.hash` (run by the `library` family); 8C adds
/// its own. A media kind of `fin-media` is its descriptor's, never a line here.
const OTHER_JOB_KINDS: &[&str] = &[
    "test.sleep",
    "test.echo",
    "test.progressFlood",
    "test.warm",
    "test.crash",
    "test.hang",
    "test.stall",
    "test.spawn",
    "test.files",
    "test.checkpoint",
    "test.oom",
    "test.call",
    "test.diag",
    "test.garbage",
    "test.exitAfterResult",
    "test.helper",
    "test.badHello",
    "test.pluginMinor",
    "test.fail",
    "test.qos",
    "test.stage",
    "library.scan",
    "library.probe",
    "library.hash",
    "media.hash",
];

/// `a` then `b`.
const fn concat<const N: usize>(a: &[&'static str], b: &[&'static str]) -> [&'static str; N] {
    let mut all = [""; N];
    let mut i = 0;
    while i < a.len() {
        all[i] = a[i];
        i += 1;
    }
    while i < N {
        all[i] = b[i - a.len()];
        i += 1;
    }
    all
}

/// Worker families (`fin-workers <family>`). `testbad` and `testplugin` are the test-only
/// families of `test.badHello` and `test.pluginMinor`.
pub static WORKER_FAMILIES: NameTable = NameTable::new(
    "WORKER_FAMILIES",
    &[
        "test",
        "testbad",
        "testplugin",
        "library",
        "media",
        "analyze",
        "plugin",
    ],
);

/// Terminating signals, lower case without `SIG`.
pub static SIGNALS: NameTable = NameTable::new(
    "SIGNALS",
    &[
        "kill", "term", "int", "hup", "segv", "bus", "abrt", "ill", "fpe", "pipe", "xcpu", "sys",
        "trap",
    ],
);

pub fn job_kind<'de, D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    Ok(JOB_KINDS.get_or_other(&String::deserialize(d)?))
}

pub fn worker_family<'de, D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    Ok(WORKER_FAMILIES.get_or_other(&String::deserialize(d)?))
}

pub fn signal_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Name>, D::Error> {
    let raw = Option::<String>::deserialize(d)?;
    Ok(raw.map(|s| SIGNALS.get_or_other(&s)))
}

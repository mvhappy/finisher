//! Every lease file name, in one place (spec §3.5 "Files", §4.9.3 "Layout").

/// The probe file's name in `.finisher/` for the server named `id`: `lease.probe-<id>`. Each
/// server only ever writes its own ([`super::ServerClock`]).
pub fn probe(id: &str) -> String {
    format!("{PROBE_PREFIX}{id}")
}

/// The prefix of every probe file's name.
pub const PROBE_PREFIX: &str = "lease.probe-";

//! Panels' shared tables (first-class spec §5.8, revision 16; plan 8K Task 16): the one source,
//! as typed const tables, of what the desktop shell, `finisherd`, `fin-plugin dev-ui` and the
//! `panel` profile must agree on. 8K builds no Electron code: the shell (sub-project 9) calls the
//! TypeScript twins of the predicates here (`@finisher/contracts/panel`), which are tested against
//! the same golden cases, exported by fin-store's `export_schema` as the schema export's root
//! `x-panel` and mirrored into `packages/contracts/src/generated/panel-tables.ts`.
//!
//! - [`headers`]: the response headers of the panel document (and every package file served with
//!   it) and of the host's frame document, and the closed media-type table;
//! - [`filter`]: the partition request filter, the primary stop (fc §5.8 item 1);
//! - [`host_filter`]: the host session's request filter (fc §5.8 item 5);
//! - [`resolver`]: the app-wide `host-resolver-rules` (fc §5.8 item 4).
//!
//! **The panel origin** (fc §5.8): `fin-panel://<hash>.<name>.<publisher>/<path>`, where `<hash>`
//! is the package's tree hash in lowercase base32 without padding (52 characters) and `<name>`
//! and `<publisher>` are the id's two parts; the scoped id's `@` and `/` never appear in the host.

pub mod filter;
pub mod headers;
pub mod host_filter;
pub mod resolver;

use schemars::JsonSchema;
use serde::Serialize;

use crate::manifest::PluginId;

/// The shell's scheme for panel package files: one origin per package and hash.
pub const PANEL_SCHEME: &str = "fin-panel";
/// The shell's scheme for its own frame document, on panel partitions only.
pub const FRAME_SCHEME: &str = "fin-frame";
/// The frame document's one origin (fc §5.8): what the panel headers' `frame-ancestors` names.
pub const FRAME_ORIGIN: &str = "fin-frame://shell";
/// The path prefix on a panel origin reserved for the host: a package file under it is never
/// served, so a package cannot shadow the host's files.
pub const HOST_RESERVED_PREFIX: &str = "/_finisher/";
/// The host stylesheet's reserved path on every panel origin (fc §5.16, "Host stylesheet"):
/// `404` until sub-project 9 ships its contents.
pub const HOST_STYLESHEET_PATH: &str = "/_finisher/base/v1.css";
/// The base32 alphabet of the origin's hash label (RFC 4648, lower case).
const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// Why a package has no panel origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginError {
    /// The tree hash is not 64 lowercase hex digits (fin-registry's `tree_hash`).
    TreeHash,
}

/// `bytes` in lowercase base32 without padding.
pub fn base32_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let ok = hex.len() == 64
        && hex
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    ok.then(|| {
        (0..32)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("checked hex"))
            .collect()
    })
}

/// The host label of a package's panel origin: `<hash>.<name>.<publisher>`.
pub fn panel_host(id: &PluginId, tree_hash: &str) -> Result<String, OriginError> {
    let bytes = hex_bytes(tree_hash).ok_or(OriginError::TreeHash)?;
    Ok(format!(
        "{}.{}.{}",
        base32_lower(&bytes),
        id.name(),
        id.publisher()
    ))
}

/// A package's panel origin, `fin-panel://<hash>.<name>.<publisher>`.
pub fn panel_origin(id: &PluginId, tree_hash: &str) -> Result<String, OriginError> {
    Ok(format!("{PANEL_SCHEME}://{}", panel_host(id, tree_hash)?))
}

/// A URL split the one way every predicate here reads it: `<scheme>://<authority><rest>`, the
/// authority ending at the first `/`, `?` or `#`. No other form is parsed (no WHATWG
/// normalisation), so the Rust and TypeScript twins agree byte for byte.
pub(crate) struct Split<'a> {
    pub scheme: &'a str,
    pub authority: &'a str,
    pub rest: &'a str,
}

pub(crate) fn split(url: &str) -> Option<Split<'_>> {
    let (scheme, after) = url.split_once("://")?;
    let ok_scheme = !scheme.is_empty()
        && scheme
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'+' || c == b'-');
    if !ok_scheme {
        return None;
    }
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    Some(Split {
        scheme,
        authority: &after[..end],
        rest: &after[end..],
    })
}

/// Whether `rest` is an absolute path that names a file plainly: it starts with `/`; its path part
/// (before `?` or `#`) has no `\`, no control character or space, no encoded dot, slash or
/// backslash (`%2e`, `%2f`, `%5c`, any case) and no `.` or `..` segment.
pub(crate) fn plain_path(rest: &str) -> bool {
    let path = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    if !path.starts_with('/') || path.bytes().any(|c| c <= b' ' || c == 0x7f || c == b'\\') {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    if ["%2e", "%2f", "%5c"].iter().any(|e| lower.contains(e)) {
        return false;
    }
    !path.split('/').any(|s| s == "." || s == "..")
}

/// The export's version: a mirror expecting another fails to generate.
pub const PANEL_TABLES_VERSION: u32 = 1;

/// The panel tables as data (the schema export's `x-panel`).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PanelTables {
    pub version: u32,
    pub panel_scheme: String,
    pub frame_scheme: String,
    pub frame_origin: String,
    pub host_app_origin: String,
    pub host_reserved_prefix: String,
    pub host_stylesheet_path: String,
    pub resolver_rules: String,
    pub resolver_excludes: Vec<String>,
    pub panel_headers: Vec<headers::HeaderRow>,
    pub frame_headers: Vec<headers::HeaderRow>,
    pub frame_panel_origin_token: String,
    pub media_types: Vec<headers::MediaTypeRow>,
    pub resource_types: Vec<String>,
    pub filter_cases: Vec<filter::FilterCase>,
    pub host_origin_cases: Vec<host_filter::HostOriginCase>,
    pub host_filter_cases: Vec<host_filter::HostFilterCase>,
}

/// The tables, in their own order.
pub fn export() -> PanelTables {
    let own = |t: &[&str]| t.iter().map(|s| s.to_string()).collect();
    PanelTables {
        version: PANEL_TABLES_VERSION,
        panel_scheme: PANEL_SCHEME.into(),
        frame_scheme: FRAME_SCHEME.into(),
        frame_origin: FRAME_ORIGIN.into(),
        host_app_origin: host_filter::HOST_APP_ORIGIN.into(),
        host_reserved_prefix: HOST_RESERVED_PREFIX.into(),
        host_stylesheet_path: HOST_STYLESHEET_PATH.into(),
        resolver_rules: resolver::APP_RESOLVER_RULES.into(),
        resolver_excludes: own(resolver::RESOLVER_EXCLUDES),
        panel_headers: headers::rows(headers::PANEL_HEADERS),
        frame_headers: headers::rows(headers::FRAME_HEADERS),
        frame_panel_origin_token: headers::PANEL_ORIGIN_TOKEN.into(),
        media_types: headers::MEDIA_TYPES
            .iter()
            .map(|(ext, ty)| headers::MediaTypeRow {
                ext: (*ext).into(),
                content_type: (*ty).into(),
            })
            .collect(),
        resource_types: own(filter::RESOURCE_TYPES),
        filter_cases: filter::FILTER_CASES
            .iter()
            .map(filter::FilterCase::from)
            .collect(),
        host_origin_cases: host_filter::HOST_ORIGIN_CASES
            .iter()
            .map(host_filter::HostOriginCase::from)
            .collect(),
        host_filter_cases: host_filter::HOST_FILTER_CASES
            .iter()
            .map(host_filter::HostFilterCase::from)
            .collect(),
    }
}

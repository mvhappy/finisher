//! The partition request filter (fc §5.8 item 1, the primary stop; owner decision 2026-11-28):
//! what each panel partition's `webRequest.onBeforeRequest` allows. One partition holds one
//! instance, so the predicate takes the instance, never a frame (S-UI1: a filter on a shared
//! session needs a frame-to-panel map, since a scheme-wide `fin-panel:` rule let one panel
//! navigate into another plugin's files). Allowed: the instance's own package origin (a plain
//! path, any resource type but `mainFrame`) and the host's frame document, only as the view's
//! `mainFrame`. Everything else is cancelled, whatever its scheme. `data:` and `blob:`
//! navigations make no request, so the filter never sees them ([`FilterCase::filter_sees`]
//! `false`): plan 8K Task 22's navigation rule must refuse them.

use schemars::JsonSchema;
use serde::Serialize;

use super::{FRAME_ORIGIN, PANEL_SCHEME, panel_host, plain_path, split};
use crate::manifest::PluginId;

/// Electron's `webRequest` resource types, as the shell's filter receives them.
pub const RESOURCE_TYPES: &[&str] = &[
    "mainFrame",
    "subFrame",
    "stylesheet",
    "script",
    "image",
    "font",
    "object",
    "xhr",
    "ping",
    "cspReport",
    "media",
    "webSocket",
    "other",
];

/// Whether a panel partition lets the request through: `id` and `tree_hash` are the instance's
/// package. A package without a panel origin (a malformed hash) allows nothing of its own.
pub fn request_allowed(id: &PluginId, tree_hash: &str, url: &str, resource_type: &str) -> bool {
    let Some(s) = split(url) else { return false };
    if !plain_path(s.rest) {
        return false;
    }
    if format!("{}://{}", s.scheme, s.authority) == FRAME_ORIGIN {
        return resource_type == "mainFrame";
    }
    let Ok(host) = panel_host(id, tree_hash) else {
        return false;
    };
    s.scheme == PANEL_SCHEME && s.authority == host && resource_type != "mainFrame"
}

/// A golden row: the instance's package, the request, and the answer.
pub struct FilterRow {
    pub id: &'static str,
    pub tree_hash: &'static str,
    pub url: &'static str,
    pub resource_type: &'static str,
    pub allowed: bool,
    pub filter_sees: bool,
}

/// An instance's package: its id and tree hash (hex, as fin-registry stores it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstancePackage {
    pub id: String,
    pub tree_hash: String,
}

/// A partition filter case, as exported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FilterCase {
    pub instance_package: InstancePackage,
    pub request_url: String,
    pub resource_type: String,
    pub allowed: bool,
    /// `false` for a navigation that makes no request (`data:`, `blob:`): the filter never sees
    /// it, so the navigation guard must refuse it.
    pub filter_sees: bool,
}

impl From<&FilterRow> for FilterCase {
    fn from(r: &FilterRow) -> Self {
        FilterCase {
            instance_package: InstancePackage {
                id: r.id.into(),
                tree_hash: r.tree_hash.into(),
            },
            request_url: r.url.into(),
            resource_type: r.resource_type.into(),
            allowed: r.allowed,
            filter_sees: r.filter_sees,
        }
    }
}

/// `@acme/storyboard` at one version.
pub const HASH_A: &str = "3f9a0c1d2e4b5a69788796a5b4c3d2e1f00112233445566778899aabbccddeef";
/// Another tree hash (another version of a package).
pub const HASH_B: &str = "c0ffee00112233445566778899aabbccddeeff00112233445566778899aabbcc";
/// The longest legal id's hash.
pub const HASH_C: &str = "0000000000000000000000000000000000000000000000000000000000000001";
/// The longest legal publisher (39) and name (64).
pub const LONGEST_ID: &str = "@puuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuub/naaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaae";

const A: &str = "@acme/storyboard";
const B: &str = "@other/tool";

const fn row(
    id: &'static str,
    tree_hash: &'static str,
    url: &'static str,
    resource_type: &'static str,
    allowed: bool,
) -> FilterRow {
    FilterRow {
        id,
        tree_hash,
        url,
        resource_type,
        allowed,
        filter_sees: true,
    }
}

const fn unseen(url: &'static str) -> FilterRow {
    FilterRow {
        id: A,
        tree_hash: HASH_A,
        url,
        resource_type: "subFrame",
        allowed: false,
        filter_sees: false,
    }
}

/// The golden cases; the instance is `@acme/storyboard` at [`HASH_A`] unless a row says otherwise.
/// Its origin is `fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme`.
pub const FILTER_CASES: &[FilterRow] = &[
    // The instance's own files, as the panel document and its subresources.
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "subFrame",
        true,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/app.js",
        "script",
        true,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/style.css",
        "stylesheet",
        true,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/img/logo.png",
        "image",
        true,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/fonts/a.woff2",
        "font",
        true,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/other.html?tab=2#top",
        "subFrame",
        true,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/_finisher/base/v1.css",
        "stylesheet",
        true,
    ),
    // The panel document is never the view's main frame: only the frame document is.
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "mainFrame",
        false,
    ),
    // The host's frame document: only as the view's main frame.
    row(A, HASH_A, "fin-frame://shell/frame.html", "mainFrame", true),
    row(A, HASH_A, "fin-frame://shell/frame.html", "subFrame", false),
    row(
        A,
        HASH_A,
        "fin-frame://shell/frame.css",
        "stylesheet",
        false,
    ),
    row(A, HASH_A, "fin-frame://shell/frame.html", "xhr", false),
    row(
        A,
        HASH_A,
        "fin-frame://other/frame.html",
        "mainFrame",
        false,
    ),
    // Userinfo, the scoped id spelled as the host, a port, an empty host, case.
    row(
        A,
        HASH_A,
        "fin-panel://x@h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://@acme/storyboard/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme:8443/ui/panel.html",
        "subFrame",
        false,
    ),
    row(A, HASH_A, "fin-panel:///ui/panel.html", "subFrame", false),
    row(
        A,
        HASH_A,
        "FIN-PANEL://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme",
        "subFrame",
        false,
    ),
    // Another package, another version of this one, and a scheme-wide `fin-panel:` match.
    row(
        A,
        HASH_A,
        "fin-panel://yd764aareizuivlgo6ejtkv3zto657yacerdgrcvmz3yrgnkxpga.tool.other/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://yd764aareizuivlgo6ejtkv3zto657yacerdgrcvmz3yrgnkxpga.storyboard.acme/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme.evil/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://evil.h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        B,
        HASH_B,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        B,
        HASH_B,
        "fin-panel://yd764aareizuivlgo6ejtkv3zto657yacerdgrcvmz3yrgnkxpga.tool.other/ui/panel.html",
        "subFrame",
        true,
    ),
    // Traversal, spelled and encoded.
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/../../yd764aareizuivlgo6ejtkv3zto657yacerdgrcvmz3yrgnkxpga.tool.other/ui/panel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/%2e%2e/%2E%2E/secret.js",
        "script",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui%2fpanel.html",
        "subFrame",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui\\..\\x.js",
        "script",
        false,
    ),
    row(
        A,
        HASH_A,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/./panel.html",
        "subFrame",
        false,
    ),
    // Every other scheme, host and port: `finisherd`'s included, and the host's own pages.
    row(A, HASH_A, "http://127.0.0.1:7777/rpc", "xhr", false),
    row(A, HASH_A, "ws://127.0.0.1:7777/rpc", "webSocket", false),
    row(
        A,
        HASH_A,
        "http://localhost:7777/panel/x.js",
        "script",
        false,
    ),
    row(A, HASH_A, "https://example.com/beacon", "ping", false),
    row(A, HASH_A, "https://example.com/", "subFrame", false),
    row(A, HASH_A, "https://example.com/x.png", "image", false),
    row(A, HASH_A, "fin-app://shell/index.html", "subFrame", false),
    row(A, HASH_A, "file:///etc/passwd", "subFrame", false),
    row(A, HASH_A, "javascript:alert(1)", "subFrame", false),
    // The longest legal publisher and name: the origin's labels stay as the id spells them.
    row(
        LONGEST_ID,
        HASH_C,
        "fin-panel://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaq.naaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaae.puuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuub/ui/panel.html",
        "subFrame",
        true,
    ),
    // Navigations that make no request: never seen by the filter.
    unseen("data:text/html,<p>out</p>"),
    unseen(
        "blob:fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/2f0b6c1e-3a1d-4e57-9d8a-1c2b3d4e5f60",
    ),
];

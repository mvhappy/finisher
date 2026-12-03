//! The response headers of panel files and of the host's frame document (fc §5.8 "Served by the
//! host, with headers the plugin cannot set"), and the closed table of what package files are
//! served as. `finisherd` reads these through the export (never a copy); `fin-plugin dev-ui`
//! reads them here; the shell passes the panel headers through unchanged.

use schemars::JsonSchema;
use serde::Serialize;

/// The panel document's policy: `default-src 'none'`; script, style, image and font sources the
/// package's own files (`'self'` is the package's origin, one per package and hash; S-UI1 showed
/// `'self'` under the sandbox's opaque origin matches the URL's origin), `data:` and `blob:` for
/// images; nothing to connect to, frame, post a form to or set as a base; no inline script and no
/// `eval` (none is allowed); the CSP `sandbox` directive, so a document opened outside its frame is
/// sandboxed too; framed only by the host's frame document.
pub const PANEL_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
img-src 'self' data: blob:; font-src 'self'; connect-src 'none'; frame-src 'none'; \
form-action 'none'; base-uri 'none'; sandbox allow-scripts allow-forms; \
frame-ancestors fin-frame://shell";

/// What a frame document's `frame-src` names: replaced by the instance's package origin.
pub const PANEL_ORIGIN_TOKEN: &str = "{panelOrigin}";

/// The frame document's policy: it runs no script of its own (its preload relays the port, fc
/// §5.9, and is not subject to CSP), may frame only the panel's package origin, and is framed by
/// nothing (it is the view's main frame).
pub const FRAME_CSP: &str = "default-src 'none'; style-src 'self'; frame-src {panelOrigin}; \
form-action 'none'; base-uri 'none'; frame-ancestors 'none'";

/// Every powerful feature, off (fc §5.8: "Permissions Policy denies every powerful feature").
pub const PERMISSIONS_POLICY: &str = "accelerometer=(), ambient-light-sensor=(), autoplay=(), \
bluetooth=(), camera=(), clipboard-read=(), clipboard-write=(), compute-pressure=(), \
display-capture=(), encrypted-media=(), fullscreen=(), gamepad=(), geolocation=(), \
gyroscope=(), hid=(), identity-credentials-get=(), idle-detection=(), local-fonts=(), \
magnetometer=(), microphone=(), midi=(), otp-credentials=(), payment=(), \
picture-in-picture=(), publickey-credentials-create=(), publickey-credentials-get=(), \
screen-wake-lock=(), serial=(), speaker-selection=(), storage-access=(), usb=(), web-share=(), \
window-management=(), xr-spatial-tracking=()";

/// Headers on every package file served from a panel origin, in order. `no-store`: a file is
/// never kept, so nothing crosses versions (the origin carries the hash besides).
pub const PANEL_HEADERS: &[(&str, &str)] = &[
    ("Content-Security-Policy", PANEL_CSP),
    ("X-Content-Type-Options", "nosniff"),
    ("X-DNS-Prefetch-Control", "off"),
    ("Permissions-Policy", PERMISSIONS_POLICY),
    ("Referrer-Policy", "no-referrer"),
    ("Cache-Control", "no-store"),
];

/// Headers on the host's frame document, in order; [`PANEL_ORIGIN_TOKEN`] is the instance's.
pub const FRAME_HEADERS: &[(&str, &str)] = &[
    ("Content-Security-Policy", FRAME_CSP),
    ("X-Content-Type-Options", "nosniff"),
    ("X-DNS-Prefetch-Control", "off"),
    ("Permissions-Policy", PERMISSIONS_POLICY),
    ("Referrer-Policy", "no-referrer"),
    ("Cache-Control", "no-store"),
];

/// What a package file is served as, by its extension (lower case); a file with any other
/// extension, or none, is not served. Media, plugins and workers would be refused by the CSP.
pub const MEDIA_TYPES: &[(&str, &str)] = &[
    ("html", "text/html; charset=utf-8"),
    ("js", "text/javascript; charset=utf-8"),
    ("mjs", "text/javascript; charset=utf-8"),
    ("css", "text/css; charset=utf-8"),
    ("json", "application/json"),
    ("txt", "text/plain; charset=utf-8"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
];

/// One response header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HeaderRow {
    pub name: String,
    pub value: String,
}

/// One served extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaTypeRow {
    pub ext: String,
    pub content_type: String,
}

pub(crate) fn rows(t: &[(&str, &str)]) -> Vec<HeaderRow> {
    t.iter()
        .map(|(n, v)| HeaderRow {
            name: (*n).into(),
            value: (*v).into(),
        })
        .collect()
}

/// The panel files' headers.
pub fn panel_headers() -> Vec<HeaderRow> {
    rows(PANEL_HEADERS)
}

/// The frame document's headers for an instance whose package origin is `panel_origin`.
pub fn frame_headers(panel_origin: &str) -> Vec<HeaderRow> {
    FRAME_HEADERS
        .iter()
        .map(|(n, v)| HeaderRow {
            name: (*n).into(),
            value: v.replace(PANEL_ORIGIN_TOKEN, panel_origin),
        })
        .collect()
}

/// What a package file at `path` is served as, or `None` (not served).
pub fn media_type(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next()?;
    let (_, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    MEDIA_TYPES.iter().find(|(e, _)| *e == ext).map(|(_, t)| *t)
}

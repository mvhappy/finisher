//! One resumable HTTPS download (4C Decisions 32 and 33, extracted from `fin-fonts` for 8C's
//! model manager, plan 8C Decision 10) and the policy model fetches add on top of it.
//!
//! - [`download`]: `<sha256>.part` with `<sha256>.part.json` `{url, received}` beside it in a
//!   directory; a later attempt asks for the rest with `Range`; the body never exceeds the
//!   declared size; the finished file must hash to the declared SHA-256.
//! - [`Http`]: `ureq` over `rustls` (`ring`, the OS trust store). Fonts use it as 4C built it
//!   (proxies from the environment, `ureq`'s redirects, lenient retries). With a
//!   [`ModelPolicy`] (opt-in, models only) it goes direct, follows at most
//!   [`MAX_REDIRECTS`] `https` hops itself and checks each one's origin; directly, it connects
//!   only to the public unicast addresses its own resolver checked ([`private_reason`]); through
//!   an HTTPS proxy ([`ProxySettings`]) it asks `CONNECT <host>:<port>` by name after a local
//!   lookup that refuses any non-public answer (and goes on by name when it gets none); it fails
//!   at once on any status but `200`/`206` or a `Content-Range` that is not exactly the rest of
//!   the file.
//! - [`download_with_retry`]: retries what [`Failure::retry`] allows, waiting the backoff
//!   between attempts and resuming from `part.json`.

mod address;
mod download;
mod http;
mod policy;
mod proxy;

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use fin_core::CoreError;
use serde_json::json;
use sha2::{Digest, Sha256};

pub use address::{PrivateReason, private_reason};
pub use download::{Target, download, download_with_retry, json_path, part_path};
pub use http::{Body, Http, HttpOptions};
#[cfg(feature = "test-hooks")]
pub use policy::TestHooks;
pub use policy::{LOCAL_LOOKUP, MAX_REDIRECTS, ModelPolicy, Origins};
pub use proxy::{NoProxy, Proxies, ProxySettings};

/// Why a request or a download failed, and whether another attempt may succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// A short camelCase reason (`http500`, `network`, `insecureUrl`, `privateAddress`,
    /// `proxy`, `proxyAuth`, `proxyConfig`, …).
    pub reason: String,
    pub message: String,
    pub retry: bool,
}

impl Failure {
    pub fn new(reason: impl Into<String>, message: impl Into<String>, retry: bool) -> Failure {
        Failure {
            reason: reason.into(),
            message: message.into(),
            retry,
        }
    }

    /// The model manager's error for this failure (plan 8C Global Constraints):
    /// `MODEL_HASH_MISMATCH {model}` for a body with another digest, else
    /// `MODEL_DOWNLOAD_FAILED {model, reason}`, whose fix names the proxy settings model
    /// downloads honour (#17; [`crate::proxy`]) and what to check for the reason.
    pub fn model_error(&self, model: &str) -> CoreError {
        if self.reason == "hashMismatch" {
            return CoreError::new(
                "MODEL_HASH_MISMATCH",
                format!("model {model}: {}", self.message),
            )
            .with_details(json!({ "model": model }));
        }
        let check = match self.reason.as_str() {
            "proxyConfig" => {
                "Fix the proxy setting the message names: HTTPS_PROXY or ALL_PROXY must be \
                 http://[user:password@]host:port (or https://… for TLS to the proxy); SOCKS is \
                 not supported. Or set it in the system proxy settings"
            }
            "proxyAuth" => {
                "The proxy asks for credentials: put them in HTTPS_PROXY as \
                 http://user:password@host:port (percent-encoded). Credentials kept by the OS \
                 are not used"
            }
            // 8C Task 29: a person took the choice back while it downloaded; the part is kept.
            "cancelled" => {
                "Its choice was taken back while it downloaded; what arrived is kept, so choosing \
                 it again (the client's models picker, or finisherd models choose) resumes it"
            }
            "proxy" => {
                "Check that this machine reaches the proxy the message names (from HTTPS_PROXY, \
                 ALL_PROXY or the system proxy settings) and that it allows CONNECT to the model's \
                 host the message names, on port 443; or set NO_PROXY for the model's host to go \
                 direct"
            }
            _ => {
                "Check that this machine reaches the model's host: model downloads go through \
                 HTTPS_PROXY or ALL_PROXY (NO_PROXY bypasses them), else the system proxy \
                 settings (Windows, macOS; PAC files are not read), else directly. Through a \
                 proxy the proxy resolves the model's host; when this machine resolves it too, \
                 every address must be public"
            }
        };
        CoreError::new(
            "MODEL_DOWNLOAD_FAILED",
            format!("model {model}: {}", self.message),
        )
        .with_details(json!({ "model": model, "reason": self.reason }))
        .with_fix(format!("{check}, then: finisherd models fetch {model}"))
    }
}

/// Lowercase hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// SHA-256 (lowercase hex) of the file at `path`.
pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = match file.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&buf[..n]);
    }
}

/// `http://` to `127.0.0.1`, `localhost` or `[::1]` (the fonts' test server).
pub fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

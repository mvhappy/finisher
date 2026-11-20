//! One resumable HTTPS download (4C Decisions 32 and 33, extracted from `fin-fonts` for 8C's
//! model manager, plan 8C Decision 10) and the policy model fetches add on top of it.
//!
//! - [`download`]: `<sha256>.part` with `<sha256>.part.json` `{url, received}` beside it in a
//!   directory; a later attempt asks for the rest with `Range`; the body never exceeds the
//!   declared size; the finished file must hash to the declared SHA-256.
//! - [`Http`]: `ureq` over `rustls` (`ring`, the OS trust store). Fonts use it as 4C built it
//!   (proxies from the environment, `ureq`'s redirects, lenient retries). With a
//!   [`ModelPolicy`] (opt-in, models only) it goes direct, follows at most
//!   [`MAX_REDIRECTS`] `https` hops itself and checks each one's origin, connects only to the
//!   public unicast addresses its own resolver checked ([`private_reason`]), and fails at once
//!   on any status but `200`/`206` or a `Content-Range` that is not exactly the rest of the file.
//! - [`download_with_retry`]: retries what [`Failure::retry`] allows, waiting the backoff
//!   between attempts and resuming from `part.json`.

mod address;
mod download;
mod http;
mod policy;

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
pub use policy::{MAX_REDIRECTS, ModelPolicy, Origins};

/// Why a request or a download failed, and whether another attempt may succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// A short camelCase reason (`http500`, `network`, `insecureUrl`, `privateAddress`, …).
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
    /// `MODEL_DOWNLOAD_FAILED {model, reason}`, whose fix says that model downloads use no
    /// proxy (the model policy checks the addresses it connects to; [`crate::policy`]).
    pub fn model_error(&self, model: &str) -> CoreError {
        if self.reason == "hashMismatch" {
            return CoreError::new(
                "MODEL_HASH_MISMATCH",
                format!("model {model}: {}", self.message),
            )
            .with_details(json!({ "model": model }));
        }
        CoreError::new(
            "MODEL_DOWNLOAD_FAILED",
            format!("model {model}: {}", self.message),
        )
        .with_details(json!({ "model": model, "reason": self.reason }))
        .with_fix(format!(
            "model downloads connect directly: proxies are not used (HTTPS_PROXY and the system \
             proxy are ignored). Check that this machine reaches the model's host, then: \
             finisherd models fetch {model}"
        ))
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

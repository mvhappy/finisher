//! A plugin registry folder built by the test-hooks fin-node (`testHooks.buildRegistry`), for
//! the tests that add one as the console does.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::fontserver::test_native_dir;

/// A `file:` URL for an absolute path. `canonicalize` gives verbatim `\\?\E:\…` paths on
/// Windows, which are not file URLs (Node: `ERR_INVALID_FILE_URL_PATH`), so the prefix goes.
pub fn url_of(path: &Path) -> String {
    let p = path.display().to_string();
    let p = p.strip_prefix(r"\\?\").unwrap_or(&p).replace('\\', "/");
    if p.starts_with('/') {
        format!("file://{p}")
    } else {
        format!("file:///{p}")
    }
}

/// Builds registry `name` from `spec` under `root` (`registry-<name>`, its keys in
/// `keys-<name>`); its folder and its root's SHA-256.
pub fn build(root: &Path, name: &str, spec: &Value) -> (PathBuf, String) {
    let dir = root.join(format!("registry-{name}"));
    let keys = root.join(format!("keys-{name}"));
    let index = super::repo_root().join("packages/fin-node/index.js");
    let script = format!(
        "const {{ testHooks }} = await import({});\
         process.stdout.write(testHooks.buildRegistry(process.argv[1], process.argv[2], process.argv[3]));",
        json!(url_of(&index))
    );
    let out = Command::new("node")
        .args(["--input-type=module", "-e", &script])
        .arg(&dir)
        .arg(&keys)
        .arg(spec.to_string())
        .env("FIN_NODE_BINARY_DIR", test_native_dir())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let built: Value = serde_json::from_slice(&out.stdout).unwrap();
    (dir, built["rootSha256"].as_str().unwrap().to_string())
}

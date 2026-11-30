//! Writes the host-features handbook page, `docs/plugins/host-features.md`, from the rows of
//! `HOST_FEATURES` (`pnpm regen` runs it, `scripts/check-handbook.mjs` compares). `-- --stdout`
//! prints the page instead of writing it. Deterministic: no timestamps.

use std::path::Path;

fn main() {
    let page = fin_plugin_api::handbook::render_markdown(&fin_plugin_api::handbook::rows());
    if std::env::args().any(|a| a == "--stdout") {
        print!("{page}");
        return;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/plugins/host-features.md");
    if let Err(e) = std::fs::write(&path, page) {
        eprintln!("cannot write {}: {e}", path.display());
        std::process::exit(1);
    }
}

//! Writes the seed corpora of the stateless decoders' fuzz targets (6B-2 Task 8):
//! `cargo run -p fin-codecs --features testing --example fuzz_seeds -- <dir>` writes
//! `<dir>/stateless_vp9/<vector>` (the first packets of each libvpx vector in `tests/data/vp9`)
//! `<dir>/stateless_av1/<stream>` (Task 7's structural streams and short SVT-AV1 clips) and
//! `<dir>/dxva_fill/<both>` (Task 12: the two, the AV1 ones with options bit 2), in the targets'
//! input format (`fin_codecs::testing::fuzz`).

use std::path::{Path, PathBuf};

use fin_codecs::testing::fuzz::{av1_seeds, dxva_seeds, vp9_seeds};

fn write(dir: &Path, seeds: Vec<(String, Vec<u8>)>) {
    std::fs::create_dir_all(dir).unwrap();
    let n = seeds.len();
    for (name, data) in seeds {
        std::fs::write(dir.join(name), data).unwrap();
    }
    println!("{n} seeds in {}", dir.display());
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("usage: fuzz_seeds <dir>"));
    let vectors = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/vp9");
    write(&out.join("stateless_vp9"), vp9_seeds(&vectors).unwrap());
    write(&out.join("stateless_av1"), av1_seeds().unwrap());
    write(&out.join("dxva_fill"), dxva_seeds(&vectors).unwrap());
}

# Upstream of the patched `wgpu-hal` copy

Finisher's copy of `wgpu-hal` is crates.io's 30.0.1, unchanged but for the patches in
`PATCHES.md` (7C Task 21, #876): wgpu's pipeline cache is Vulkan-only, and Finisher's confined
media workers need a Metal shader archive of Finisher's own (spec 7 §25.4).

| | |
|---|---|
| Crate | `wgpu-hal` 30.0.1 (crates.io), the version the rest of the tree's `wgpu` 30.0.1 takes |
| Tarball SHA-256 | `b6b7fb58561a792bc237628ba0792e332de418fefe145f13b5ed8201e6d52f58` |
| Upstream repository | `https://github.com/gfx-rs/wgpu`, path `wgpu-hal`, commit `40f4a34ebaf56f9a046231f54125ad046239d3f3` (from the crate's `.cargo_vcs_info.json`) |
| Licence | MIT OR Apache-2.0 (`Cargo.toml`'s `license`; `LICENSE.MIT` and `LICENSE.APACHE` kept here), read 2026-12-01 before vendoring |
| Wired in as | `[patch.crates-io] wgpu-hal = { path = "third_party/wgpu-hal" }` in the workspace `Cargo.toml` |

## Changed from the tarball

- Deleted: `examples/`, `Cargo.toml.orig`, `Cargo.lock`, `.cargo_vcs_info.json`, `.cargo-ok`;
  `Cargo.toml`'s `[[example]]` tables.
- `Cargo.toml`: `objc2-metal` gains the `MTLBinaryArchive` feature and `objc2-foundation` the
  `NSArray` and `NSURL` features (crates already in the tree; no new crate).
- Line endings: `src/vulkan/descriptor.rs` has CRLF in the tarball; git stores it with LF
  (normalised on commit), its only difference.
- The source patches in `PATCHES.md`.

## The drift guard

`MANIFEST` (Finisher's) holds the BLAKE3 hash of every tarball file the copy keeps outside
`src/metal/`, line endings normalised to LF, headed by the version; `Cargo.toml`'s hash is of the
tarball's with exactly the edits above (`scriptedCargoToml`), so any other change to it fails.
`scripts/check-wgpu-hal-copy.mjs` (in `pnpm gates`) fails when such a file differs, is added or
is missing, or when the copy's version is not the one `Cargo.lock` locks; with `--verify` (CI)
it compares `MANIFEST` with the tarball, whose SHA-256 is the one above, and `--write` rewrites
it from the tarball after a re-copy.

## Leaving the copy

When upstream's Metal backend gains a pipeline cache over `MTLBinaryArchive` that can be opened
from a path read-only and whose libraries can come from it, Finisher moves to it and drops this
copy. On a `wgpu` upgrade, re-copy the matching `wgpu-hal` and re-apply `PATCHES.md`.

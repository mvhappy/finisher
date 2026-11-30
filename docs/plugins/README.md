# Plugins

Finisher treats a plugin as a first-class citizen. Whatever the host does for a bundled plugin
it does for a third-party plugin that declares the same contribution and holds the same grants:
no host code path gives a capability by publisher, id or source. Bundled and third-party
plugins share one manifest, one permission vocabulary, one host API, one protocol and one
validator, and the only differences that are allowed are those of trust (how a pack is
installed, signed and reviewed), never of capability. The principle and its tests are
[first-class design §2](../specs/2026-11-15-plugins-first-class-design.md).

Everything the host offers a plugin is therefore written down once, in `HOST_FEATURES`
(`crates/fin-plugin-api/src/features.rs`), and every row of this handbook is generated from it
together with the doc comments of the types it names, so a feature cannot exist without its
page and a page cannot outlive its feature. A manifest lists the features it relies on in
`requires`. `pnpm regen` writes the page and `pnpm gates` fails when it has drifted.

- [Host features](host-features.md): the contribution kinds the host consumes, the methods it
  serves, the fields a later step added, and the model and wire rows (generated; do not edit).

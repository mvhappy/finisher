# fu-dep-age-cache

Goal: no script caches or installs under `<repo>/target`; one shared rule (scripts/cache-root.mjs).
Status: done; the dep-age caches, the wasm-bindgen tools root, the preview harness target and
Playwright's results follow `CARGO_TARGET_DIR` (outside the checkout), else the user cache dir.
Next step: review and merge.
Blockers/questions: none.
Last verification: node --test touched scripts (88 pass, 5 skipped); pnpm check:dep-age (no target/); pnpm gates (57 passed).

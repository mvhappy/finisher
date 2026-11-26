# fu-6f-t13-decode

Goal: 6F Task 13: decoder pool, GOP fetch, frame ring, codec probe, decode harness rows.

Status: done; unit tests and harness `decode` rows pass (Chromium, Electron, open-codecs).

Next step: controller review and merge into the batch branch.

Blockers/questions: none.

Last verification: `pnpm --filter @finisher/preview test` 105/105; playwright decode+smoke 23 passed 1 skipped; clippy fin-wasm (native, wasm32) clean but for fin-store's existing warning.

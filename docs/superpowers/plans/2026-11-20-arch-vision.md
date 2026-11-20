# Architecture stream G: agent vision — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

*Written 2026-11-20 (CET) for two owner decisions that follow arch D52 (#324): `fin look` fits
the model's image limit by default (#331), and a setting that stops rendered frames reaching
the model provider (#359). One task per Gitea issue, each on its own branch from
`sp4c-edit-breadth`, landed before the next starts: Task #331, then Task #359.*

**Spec:** `docs/specs/2026-11-01-finisher-architecture-design.md` §2 (D16, D52, D54);
`docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §4.4, §4.5, §4.6;
`docs/specs/2026-11-07-sub-project-6-media-engine-design.md` §3.3.

---

## Task #331: `fin look` fits the model's image limit by default

**Branch:** `arch-331-look-fit`. **Files:** `crates/fin/src/commands/look.rs` (the fit and its
unit tests), a new `packages/contracts/images.json` (G1), a new `crates/fin/src/images.rs`
(reads it), `apps/finisherd/src/agent/builtin/tool-images.ts` (`IMAGE_LIMITS.side` from the
same JSON), a new `packages/contracts/src/images.ts` and `"./images"` in the package's
`exports`; specs: agent §4.4, arch §2 under D54. Not on a parked branch: `cli_look_online.rs`,
`media.look.ts`, `scripts/e2e/look.mjs` and `packages/contracts/registry.json` are, so the
end-to-end check of the fit is a new test file, not an edit of those.

**Today.** With no `--size` the server draws each frame at the timeline's resolution
(`media.look`; the kind checks the drawn size against `size` only when one was named). Since
#324 the built-in loop shows a frame to the model only when its long side is ≤ 2000 px
(`IMAGE_LIMITS.side`); a default look on a 4K timeline (3840×2160) is not shown, and the label
asks the agent to call again with a smaller `--size` of the same aspect, which costs a call.
`fin` reads the timeline (its `resolution`) from the branch snapshot before it sends the look.

**Owner decision (2026-11-20, #331):** fit by default. With no `--size`, `fin look` scales the
frame to fit the model's image limit, keeping the aspect; an explicit `--size` behaves as today.

### Open design points (options; recommendation first)

**G1. How `fin` learns the limit.**
- (a) *Recommended:* a committed JSON beside the budget table, `packages/contracts/images.json`
  (`{version, modelImage: {maxSide: 2000, maxBytes, perResult, perRequest, requestBytes,
  step}}`), compiled into `fin` (`include_str!`, as `budget.rs` reads `budgets.json`) and read by
  `tool-images.ts` through `@finisher/contracts/images`, so the loop's cap and `fin`'s fit cannot
  drift. No server round trip, works the same for every provider (the CLI agents run the same
  `fin`), and a hosted server with another limit ships its own build anyway.
- (b) Ask the server: a field on `media.capabilities` or the `media.look` answer. One more call
  (or a two-step look), and the limit is a property of the model, not the media worker.
- (c) A Rust constant in `fin` and a test pinning it to the TS `IMAGE_LIMITS.side`.

**G2. Rounding.** Long side `L`, short side `S`, limit `M` (2000).
- (a) *Recommended:* only shrink (`L ≤ M` → the timeline's size, sent as today: no `size`);
  else the long side becomes `M` and the short `max(1, round_half_up(S·M / L))` in integers
  (3840×2160 → 2000×1125, 4096×2160 → 2000×1055, 2160×3840 → 1125×2000). Odd sides are fine
  for a PNG.
- (b) Round the short side down to even (codec-friendly, irrelevant for PNG; distorts the
  aspect slightly more).

**G3. What the answer says.**
- (a) *Recommended:* nothing new: each frame's `width`/`height` already shows the size drawn,
  and `fin view` shows the timeline's resolution. The `--size` help says the default.
- (b) An additive `fit: {maxSide, from: {width, height}}` on the answer when a fit applied
  (needs the output schema in `registry.json`, which a parked branch holds).

**G4. Byte cap.** A 2000-px PNG of busy footage can pass 3.75 MiB and still not be shown. Fit
by pixels only (the owner's words: the 2000-px limit); the label already names the byte cap.
Recommended: no byte-driven fit; file a follow-up only if evaluation shows it happens.

**Decided (design review, 2026-11-20):**
- *G1:* (a), narrowed: `images.json` holds only the number with two readers,
  `{version: 1, modelImage: {maxSide: 2000}}` (the budget table's rule: a number more than one
  side reads). `IMAGE_LIMITS` keeps its shape and other values; `side` comes from
  `@finisher/contracts/images` (schema-decoded like `budgets.ts`). The Rust reader is
  `crates/fin/src/images.rs`, not `budget.rs` (timeouts). (b) puts a loop limit on the media
  worker and costs the call the issue saves; (c) is the drift the precedent prevents.
- *G2:* (a). Long side ≤ M: no `size` sent (request and dedupe key as today); else long = M,
  short = `max(1, (2·S·M + L) / (2·L))` in `u64`.
- *G3:* (a), no new output field (b would widen the D54 output schema). The `--size` help:
  "default: the timeline's resolution, scaled down to at most 2000 px on its long side, keeping
  the aspect; name a size for a larger frame".
- *G4:* no byte-driven fit here (`fin` cannot know the PNG size before the render); filed as
  #362 (no real busy footage decodes on this test host, so the size is an estimate there).
- *Spec note adds:* the `media.look` RPC is unchanged (no `size` is still the timeline's
  resolution); the side-cap label stays (an explicit `--size` over 2000 still meets it); a
  timeline over 8192 px with no `--size`, once `INVALID_RANGE`, now looks at the fitted size.
- *Escalation:* none (no D-row or owner decision changes, no new flag or field, the RPC is
  untouched; the smaller default is the owner's decision as worded).

### Steps

- [ ] **1. Failing tests** (`look.rs` unit tests): `fit_size(3840, 2160, 2000) == Some((2000,
  1125))`, portrait, square, 1920×1080 → `None`, an extreme `8192×1` → `(2000, 1)`, `4096×2160` → `(2000, 1055)`,
  `2000×1125` → `None`, `2001×2001` → `(2000, 2000)`; and the payload: no `--size` on a 4K
  timeline sends `size: {2000, 1125}` (with `--no-wait` too), a timeline ≤ 2000 sends no `size`,
  an explicit `--size 3000x10` is sent unchanged. Run `cargo test -p fin look` — fails.
- [ ] **2. The limit's single source** (G1): the JSON, its Rust reader with a test that the
  value decodes, `tool-images.ts` reading it; `pnpm --filter finisherd test agent-builtin-images`.
- [ ] **3. Implement** the fit in `look::run` from `tl.resolution`; tests pass.
- [ ] **4. Specs:** a "Design (2026-11-20, #331)" note in agent §4.4 and in arch §2 under D54
  (the default is part of `fin look`'s contract); the `look.rs` header.
- [ ] **5. Verify:** `cargo test -p fin`, `cargo clippy -p fin`, `pnpm --filter finisherd test`,
  `pnpm typecheck`; before landing the full set.

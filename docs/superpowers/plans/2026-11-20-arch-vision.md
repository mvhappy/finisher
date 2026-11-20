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

---

## Task #359: a setting that stops rendered frames reaching the model provider

**Branch:** `arch-359-frames-off`. **Files:** `apps/finisherd/src/agent/settings.ts` (the key and
its reader), `apps/finisherd/src/agent/builtin/tool-images.ts` (the withheld note),
`apps/finisherd/src/agent/builtin/loop.ts` and `apps/finisherd/src/agent/wiring.ts` (read per
use); tests `apps/finisherd/test/agent-builtin-images.test.ts` and an agent-settings test; specs:
agent §4.4 and the `agents.*` settings list (`settings.ts` header). **Parked:** every
`apps/finisherd/src/agent/claude/*` and the Claude Code fakes are on `sp7d-t20` (7D/7E-2), which
has not landed: the CLI-provider part is a follow-up issue, not edited here.

**Today.** Since #324 a frame a `fin` result names reaches the model as an image part whenever
the catalogue says the model takes images (`info.capabilities.images`, read at open): `attachImages`
turns a result's frames into references and a label; before each request `materialise` reads the
shown ones and adds the images. Claude Code and Codex read the PNG themselves (their own file
and image tools) and send it to their provider; Finisher does not see that step.

**Owner decision (2026-11-20, #359):** rendered frames keep going to the provider by default
(D52). A server setting, overridable per project, stops it: with it off, image tool results
reach the model as a text note saying frames are withheld by the owner's setting, and the
agent keeps working on non-pixel evidence. Default on.

### Open design points (options; recommendation first)

**H1. The setting's name, place and override.**
- (a) *Recommended:* `settings.json` `agents.frames: {send?: boolean, projects?: {<projectId>:
  boolean}}`: `send` absent or `true` is on; a project's entry, either way, wins over `send`.
  Owner-only by construction (the sandbox denies agents `settings.json`, §8), hand-edited like
  `agents.claudeCode.autoMode` (no new RPC), read per use. A bad value is one reported problem
  naming the key and **fails closed: withheld** (the privacy-safe reading, unlike `autoMode`'s).
- (b) A key in `finisher.project.json` (as `collect`, set by an RPC like
  `diagnostics.project`): travels with the project, but a project file is shared data, so a
  collaborator's copy could turn sending back on against this server's owner; and it needs a new
  RPC and command.
- (c) A control-plane table row per project (as `branch_policy`) with an owner RPC: durable and
  auditable, more surface than the decision asks.

**H2. When it is read.** (a) *Recommended:* per use: at each attach (a tool result) and at each
request (`materialise`), so turning it off withholds frames already in the conversation from the
next request on; turning it back on shows them again (the references were kept). (b) At session
open only (as `capabilities.images`): simpler, but a running session keeps sending after the owner
says stop.

**H3. The note.** (a) *Recommended:* the same wire form as a frame that is not shown: the label's
user message, each frame listed with `not shown (withheld: the owner's setting stops rendered
frames reaching the model provider; use non-pixel evidence such as fin view, fin probe or
captions)`, no image parts, so a resume and a live request read alike and the window counts no
image tokens. (b) One line appended to the tool message's text.

**H4. Models without image input.** (a) *Recommended:* unchanged (today's text byte for byte):
they were never sent frames, so there is nothing to withhold. (b) The note for them too.

**H5. Audit.** (a) *Recommended:* a `notice {framesWithheld: {providerId, count}}` per result
withheld, beside `toolImages`, so the session shows why the model saw no frames; no journal
change. (b) Nothing beyond the label.

**H6. CLI providers (Claude Code, Codex).** Their file and image tools read the PNG directly, so
Finisher must deny those reads (Claude Code: a permission rule denying `Read` of `*.png` under the
workspace, or its MCP host's image result; Codex: `view_image` off) and tell the model why. The
files are on `sp7d-t20`; recommended: a follow-up issue naming both mechanisms, done after that
branch lands.

**Decided (design review, 2026-11-20):**
- *H1:* (a), `agents.frames: {send?, projects?: {<projectId>: boolean}}`, hand-edited, no RPC;
  the key is not built-in-only, so the CLI follow-up reuses it. The loop gets it through a
  dependency, `BuiltinDeps.sendFrames?: (projectId) => FramesPolicy` (absent: on), wired in
  `wiring.ts` to a `settings.ts` reader: `builtin/` never reads server data. **Fail closed**
  (the owner's 2026-11-18 rule, a mistyped value never turns sending on): an unreadable file or
  a non-object `agents`, `agents.frames` or `projects` withholds for every project; a non-boolean
  `send` withholds except for a project with a valid boolean entry; a non-boolean project entry
  withholds for that project. Its own reader; the problem is logged once at start through
  `readAgentSettings`, never per use.
- *H2:* (a) per use, but withheld only in `materialise`; `attachImages` is unchanged (references
  are local metadata), so off → on shows the same frames again and resume needs no change. Read
  just before `materialise` in the model call; a request in flight finishes as built, retries
  included.
- *H3:* (a), the label's user message with no image parts and **one note line per result**:
  "No frame of this result is shown: the owner's setting stops rendered frames reaching the
  model provider. Work from non-pixel evidence (fin view, fin probe, captions)." `imageTokensOf`
  counts 0 when withheld (the gate, the 85 % stop and compaction).
- *H4:* (a) unchanged byte for byte (no `frames` for those models, no notice).
- *H5:* (a) `notice {framesWithheld: {providerId, count, reason: "off" | "invalid"}}` at attach
  when withheld (a result attached while on and withheld later gets none); check that unknown
  notice names are ignored downstream.
- *H6:* follow-up issue. Until it lands, "off" does not cover Claude Code or Codex: say so in
  §4.4 and the `settings.ts` header, and log one line at start from `wiring.ts` when frames are
  off anywhere and a CLI is enabled. The follow-up is best-effort with named residuals (the
  CLI's shell can read a PNG; auto mode's self-approved calls never reach Finisher) or needs a
  sandbox read-deny on the frame folders.
- *Residual (spec):* `workspace_read` of a `.png` gives lossy UTF-8 text (≤ 256 KiB), not an
  image; not blocked.
- *Escalation:* none; reported to the owner: the key is hand-edited (no command or UI, keyed
  by project id), the fail-closed reading, and the CLI gap until the follow-up.

### Steps

- [ ] **1. Failing tests:** settings reader (`send` absent/true/false, a project entry either
  way, the fail-closed granularity above); `attachImages` unchanged; `materialise(…,
  {withheld})` emits no image parts and one note line per result; `imageTokensOf` 0 when
  withheld; on → off → on in one session shows the same references again; a resumed session and
  a compaction call with it off send no image parts;
  the loop with the setting off sends no image parts on a model that takes images, and with it
  on sends them (both values); a model without images is byte-identical either way.
- [ ] **2. Implement** the reader, the `withheld` path, the per-use read in the loop.
- [ ] **3. Specs:** "Design (2026-11-20, #359)" in agent §4.4 and the `agents.*` settings list;
  `settings.ts` header.
- [ ] **4. Follow-up issue** for H6: filed as #365.
- [ ] **5. Verify:** `pnpm --filter finisherd test`, typecheck, gates; the full set before landing
  (`pnpm e2e` if the server path changed).

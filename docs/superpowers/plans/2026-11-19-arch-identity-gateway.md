# Architecture stream D: agents in the cloud and identity — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

*Written 2026-11-19 (CET) for the owner's architecture decisions D52, D53 and D44 (arch spec §2).
One task per Gitea issue, each on its own branch from `sp4c-edit-breadth`, landed before the
next starts: Task D52 (#324), then Task D53 (#309). Not in this stream: #322 and #323 (wait for
7G).*

**Spec:** `docs/specs/2026-11-01-finisher-architecture-design.md` §2 (D7, D28, D44, D52, D53);
`docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §4.1, §4.2, §4.4, §10, §12.4;
`docs/specs/2026-11-07-sub-project-6-media-engine-design.md` §3.3.

---

## Task D52 (#324): `ModelGateway` as an interface; image tool results for the built-in loop

**Branch:** `arch-324-model-gateway`. **Files (none on a parked branch):**
`apps/finisherd/src/secrets/gateway.ts`, `apps/finisherd/src/agent/builtin/{loop,request,compat,loop-history,tools}.ts`,
a new `apps/finisherd/src/agent/builtin/tool-images.ts`, `apps/finisherd/src/agent/wiring.ts`,
`apps/finisherd/src/agent/planner.ts` (only if the start check moves to the gateway); tests
`apps/finisherd/test/{secrets,agent-builtin-loop,agent-model-clients,agent-compaction}.test.ts`
and a new `apps/finisherd/test/agent-builtin-images.test.ts`.

**Today.** `ModelGateway` is a class with `hasKey(projectId)`, `withKey(projectId, sessionId, f)`
and `forget(sessionId)`; the loop takes `client: (preset) => ModelClient` and
`gateway.withKey` separately, and `ModelClient.stream(req, key, signal)` receives the key per
call. A `tool` message's content is a string; `fin look` answers `{frames: [{at, file, width,
height, plan, source, …}]}` with `file` an absolute path to a PNG (default
`<project>/workspace/shared/look/`), so the model only sees paths. The catalogue already knows
per model whether it takes image input (`capabilities.images`, from OpenRouter's
`input_modalities`).

### Open design points (options; recommendation first)

**G1. Interface surface.**
- (a) *Recommended:* the gateway owns the model call. `interface ModelGateway { status(projectId):
  GatewayStatus; client(ctx: {projectId, sessionId, preset}): SessionModelClient; forget(sessionId) }`
  where `SessionModelClient.stream(req, signal)` is today's `ModelClient.stream` with the key
  supplied inside. The loop's deps become `gateway: ModelGateway` (replacing `client` and
  `gateway.withKey`). `LocalModelGateway` (the open core's) composes today's key pick, audit and
  zero-fill with `openrouterClient`/`localClient`; the hosted implementation calls its own
  endpoint on managed credits and never has a user key. `GatewayStatus = {ready, basis:
  "userKey" | "managed" | "none", scope?: "project" | "server"}` replaces `hasKey` for the
  start check.
- (b) A thin interface over today's surface (`ready`, `withCredential(ctx, f: (auth: {bearer,
  baseUrl}) => …)`, `forget`): the cloud hands out a short-lived token to a metering proxy. Less
  code moves, but the loop keeps holding a bearer, and metering lives in a proxy outside the
  interface.

**G2. Metering hook.**
- (a) *Recommended:* none on the interface. The gateway's `stream` wrapper sees every attempt's
  `AttemptCost` (`retry`, `failed`, `done`); the hosted implementation meters there and refuses an
  attempt with `PROVIDER_AUTH {reason: "credits"}` (the code a 402 maps to today) before it
  goes out. The loop's `CallGate` (Finisher's budgets) is unchanged and stays the first bound.
- (b) An explicit `meter: {admit(ctx, projected), settle(ctx, cost)}` on the interface, called by
  the loop next to `gate`.

**G3. Model list.**
- (a) *Recommended:* not on the interface. The `Catalogue` stays the source of model metadata
  and prices; a hosted implementation that serves fewer models refuses others with
  `MODEL_UNKNOWN {reason: "notOffered"}` at `client()`/first call.
- (b) `models(projectId)` on the gateway, which the planner and `agent.providers` read.

**I1. Which tool results carry images.** (a) *Recommended:* any `fin` result whose `stdout` JSON
has `frames: [{file, width, height}]` with `file` a `.png` (covers `fin look` and `fin wait` /
`fin job show` of a look job); (b) only `argv[0] === "look"`.

**I2. How a frame's bytes reach the loop.** (a) *Recommended:* the loop reads the file through a
`FrameReader` dep (`read(projectId, file) → {data, width, height} | {refused: reason}`): real
path under `<project>/workspace/` (the session's own or `shared/`), a regular file, PNG
signature, at most the byte cap. The local wiring resolves the project folder with
`registry.dirOf`. (b) A fetch through `media.url` (an HTTP round trip from `finisherd` to
itself; useful only once D38's materialiser moves frames off the host).

**I3. Limits.** *Recommended:* an image is sent when it is ≤ 3.75 MiB of PNG (≤ 5 MB as base64,
the strictest common upstream limit) and its long side ≤ 2000 px; at most 8 images per tool
result; at most the newest 20 images in one request (older ones become their text label only:
this changes an old message only once the conversation passes 20 images). An image past a cap
stays a path, with a one-line note in its label telling the agent to call `fin look` again with
`--size` (e.g. `960x540`). Image tokens are estimated as ⌈w·h / 750⌉ for the context stop, the
compaction threshold, the gate's projection and a failed attempt's estimate (base64 bytes are not
counted as text).

**I4. Wire form.** (a) *Recommended:* the `tool` message stays the JSON text it is today; after
the reply's tool messages one `user` message carries, per result with images, a text label
(`Frames returned by tool call <id> (fin): not a message from the person`) followed by its
`image_url` parts. Portable across every Chat Completions server. The neutral `tool` message
gains `images?: ImageBlock[]`; `chatBody` emits the trailing user message. (b) Image parts inside
the `tool` message's content (not in the OpenAI schema; upstream support varies).

**I5. A model without image input** (catalogue `images: false`, and the local preset unless its
family says so): the result is the text it is today, no note. `BUILTIN_CAPABILITIES.images`
stays false (it is the prompt-image capability, which this task does not add).

**I6. Resume.** (a) *Recommended:* with the result, the loop emits `notice {toolImages:
{providerId, images: [{file, width, height, bytes, hash}]}}` (hash: BLAKE3 of the PNG); the
rebuild re-reads each file and checks the hash; a missing or changed frame is sent as its label
with `[frame no longer available]`, so a resume never shows the model a different picture. (b)
Re-read by path with no check.

**I7. Capture and journal.** The capture is the exact bytes sent, base64 included; the journal
already stores per-turn deltas (an image is stored once, in the turn that added it) and its 4 MiB
blob cap truncates a larger delta. Storing images as their own blobs (spec §12.4) needs
`journal.ts`, which is on a parked branch: a follow-up issue, not this task.

### Decisions (design review, 2026-11-19; none needs the owner)

- **Decided (design review, 2026-11-19): G1 (a).** `ModelGateway { status(projectId):
  {ready, basis: "userKey" | "managed" | "none", scope?}; client({projectId, sessionId, preset}):
  {stream(req, signal)}; forget(sessionId) }` in `secrets/gateway.ts`, with `LocalModelGateway`
  taking `(preset) => ModelClient`. `compat.ts`'s `ModelClient.stream(req, key, signal)` keeps its
  key argument: the local gateway passes a `KeySource` built from today's `withKey` body (pick,
  audit, zero-fill, scrub unchanged). The gateway is always built (no store: `basis: "none"`), so
  the loop's optional gateway and `noKey` fallback for `openrouter` go. The local preset passes
  through as today (no key, no running check, no audit; §10's "first local use audited" stays
  unbuilt). `client()` may throw (no local endpoint). `planner.ts` and `admin.ts` stay; wiring's
  `hasKey` reads `gateway.status(p).ready`. Under managed credits the built-in harness reports
  `signedIn: true` and `openrouter: {keySet: false, projects: []}`; a `managed` field is a
  contracts change for the cloud work.
- **Decided: G2 (a).** No metering method. An implementation meters from the `retry`/`failed`/
  `done` costs of its own stream and may refuse an attempt by throwing a `FinError` from `stream`
  before any byte is sent (hosted: `PROVIDER_AUTH {reason: "credits"}`). `settleGeneration` stays
  off the interface.
- **Decided: G3 (a).** No model list; a hosted refusal is `MODEL_UNKNOWN {reason: "notOffered"}`
  from `client()`.
- **Decided: I1 (a), tightened.** Only the `fin` tool, only `ok` results whose stdout parsed as
  JSON; frames at `stdout.frames` (`fin look`), `stdout.result.frames` (`fin job show`) and
  `stdout.jobs[].result.frames` (`fin wait`). No command allow-list: the reader's confinement is
  the boundary. (Note for the owner, not a question: rendered frames of the user's footage now go
  to the model provider by default, as D52 asks.)
- **Decided: I2 (a).** `FrameReader` takes a project-relative path (an absolute `file` outside the
  project folder is refused); real path under `workspace/<sessionId>/` or `workspace/shared/`,
  never another session's; `lstat` regular file, read at most cap + 1 bytes, PNG signature, width
  and height from IHDR (not the JSON), BLAKE3 hash. Media spec §3.3: read server-side by the loop;
  neither bytes in the answer nor `media.url`.
- **Decided: I3.** Per image ≤ 3.75 MiB and long side ≤ 2000 px; the first 8 per result; per
  request at most 20 images and 12 MiB raw. The window is a pure function of the message list and
  steps by 10: with N images, send ordinals above `10·max(0, ⌈N/10⌉−2)`; the byte cap drops whole
  steps the same way. It applies to every request, compaction included. The over-cap note asks for
  "a smaller `--size` with the same aspect". Image tokens ⌈w·h/750⌉.
- **Decided: I4 (a), images first.** After the reply's tool messages, one user message: per result,
  its image parts, then a text label naming the call and listing the frames (index, `at`, file,
  omission notes) and saying it is not a message from the person. The message ends in text, so an
  explicit-cache breakpoint lands on the label; when the last neutral message is a `tool` with
  images, the breakpoint goes on that user message.
- **Decided: I5.** `images: false` (read when the session opens) gets today's bytes exactly; a
  rebuild under such a model drops recorded images; results without a `toolImages` notice stay
  text. `BUILTIN_CAPABILITIES.images` stays false.
- **Decided: I6 (a), one path for live and resume.** History holds references only
  (`{file (project-relative), width, height, bytes, hash}`); before each `stream` a materialise
  step loads the in-window references through `FrameReader` (cache keyed by hash, bounded by the
  window) and checks the hash; a mismatch or missing file is the label plus `[frame no longer
  available]`. The notice is `toolImages {providerId, label, images}` with the label verbatim.
- **Decided: I7.** Capture stays the exact bytes; journal image blobs are a follow-up issue.
  §12.4 deviation: with training on, a turn adding more than about 4 MiB of images is stored
  `truncated: true`, as is the from-0 delta after a window step or a compaction.

- **Review (Codex, 2026-11-19) fixes:** the reader confines again after the open (real path
  and the opened file's identity) and by folder identity, not by case-folded names; nothing is
  cached between requests (live and resume read the same); an interrupt while frames are read
  sends nothing (the loop checks, and the client aborts an attempt whose signal was already
  aborted); a result's frames are bound to their own call in the rebuild (a later reply may
  reuse the id); the estimate replaces the last call's image tokens with the current window's;
  a finished stream is closed; `status()` treats an unreadable store as no key.

### Steps (test-first)

- [x] **1. Interface.** Test (`secrets.test.ts`): `LocalModelGateway` satisfies `ModelGateway`;
  `status()` reports `{ready, basis: "userKey", scope}` and `{ready: false, basis: "none"}`;
  every existing `withKey` behaviour (pick order, refusal codes, audit, zero-fill, scrub) holds
  through `client(ctx).stream`; the local preset needs no key. A fake hosted gateway in
  `agent-builtin-loop.test.ts` drives a run with no key and refuses an attempt with
  `PROVIDER_AUTH {reason: credits}`: gate reservation released, no `usage`. A test helper wraps a
  `ModelClient` and a key into a `ModelGateway` for the existing `drive({client})` tests. Wiring
  builds `LocalModelGateway`; `hasKey` reads `status()`.
- [x] **2. Neutral images.** Test (`agent-model-clients.test.ts`): `chatBody` with `tool`
  messages carrying images emits them, then one user message (images, then label), keys in fixed
  order, the breakpoint on the label under `caching: explicit`; `usageOrEstimate` subtracts base64
  characters and adds pixel tokens.
- [x] **3. Frames to images** (`tool-images.ts`: detection, reader, window, materialise, label;
  loop gains about 30 lines). Tests (`agent-builtin-images.test.ts`, fake model server, real PNG
  fixtures): `fin look` / `job show` / `wait` shapes; truncated or non-JSON stdout; a model with
  `images: false`; symlink escape, another session's folder, a non-PNG named `.png`; IHDR size
  differing from the JSON; > 8 frames; the byte and side caps; the window at 21 and 31 images and
  the 12 MiB cap; parallel reads keep call order; an interrupted call; a steer after an image
  message; the compaction request obeys the window; context estimate counts pixels, not base64.
- [x] **4. Resume.** Tests: the rebuild sends the same request bytes; rollback; resume under a
  model with `images: false`; a frame changed or deleted between the result and the next request
  (live and resume) gives `[frame no longer available]`.
- [x] **5. Spec.** Record the decisions as "Design (2026-11-19, #324): …" in agent spec §4.4,
  §10 (with what `status` and `agent.providers` report under managed credits) and §12.4 (the
  deviation), and media spec §3.3; mark them built.
- [x] **6. Follow-up issues:** journal image blobs (§12.4); a per-model image-input setting for
  local models; look-size guidance or a `fin look` fit flag (a D54 contract change: owner); the
  local-preset grant audit (§10); a `managed` field in `agent.providers` (contracts).

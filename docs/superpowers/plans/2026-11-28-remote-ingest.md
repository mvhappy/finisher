# Remote ingest — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics and security (the staging file and its resumable hash, placement beneath the project folder, session ownership, quotas and the HTTP chunk route, the lifecycle of abandoned sessions), `sonnet` for plumbing (contracts and codes that copy an existing feature module, the store chain, docs).

**Goal:** a paired device (phone, web, a remote desktop shell) puts a local file into a server-side project's `sources/` with a **chunked, resumable, integrity-checked upload** (arch §20, §6.3 "Remote media"), and then imports it by its server-side location through the importers and file commands that exist (`asset.probe` → `tx.commit` `asset.add`). After this plan:
- **`ingest.*` RPCs** (a new feature module) open, resume, inspect, list and cancel an upload **session** owned by one device principal; there is **no job-only upload RPC** (owner decision 2026-11-28): an upload is not a job and no job kind takes bytes from a client;
- the chunk bytes travel over **HTTP** on the listener the device already uses, through a session-bound **capability URL** (the media capability URL pattern of sub-project 6 §7.3, reversed), outside the HTTP front's 16 KiB JSON cap, which control-plane §5.13 keeps for the pairing and token endpoints only ("5B leaves room for a later device-scoped … media upload");
- bytes are **staged server-local** under `<server-data>/ingest/<sessionId>/`, verified per chunk and as a whole against the declared **full BLAKE3 `contentHash`** (required before phone footage uploads: mobile decisions §2 "Assets", arch D40), then **placed write-once** into `<project folder>/sources/` beneath the project root, with no symlink followed, and answered as a schema 9 **`location {root: {kind: "project"}, path: "sources/<name>"}`** with its `fp2:` fingerprint and `blake3:` content hash;
- **quotas** (per file, per device, per server, disk headroom), **ownership** (a session is visible and writable only to its device), **expiry** of abandoned sessions, and **revocation** (a revoked device's sessions end and their staging is deleted) are enforced and tested;
- the server announces the feature through `server.hello`'s `capabilities` (arch D39, client-contract D-6: capabilities are the RPC tags), and the rule "phone and web clients hide import commands until the server lists `ingest.begin`" is recorded where the clients' plans read it.

**Spec:** `docs/specs/2026-11-01-finisher-architecture-design.md` (cited as *arch §n*): §6.1 (project layout: `sources/` "optional managed copies of media"), §6.3 "Remote media" and "Identity without reading terabytes" (D40 as built), §20 ("Remote ingest: chunked, resumable uploads from a client to a remote server's project `sources/`, with progress and integrity checks"). `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` (*cp §n*): §5.3 (DPoP, tokens, tickets), §5.4 (the device principal), §5.5 (listener limits, the HTTP front), §5.7 (allowed roots for devices), §5.13 (owner, mobile, 2026-11-08: room for a device-scoped media upload; the 16 KiB cap only on pairing and token endpoints), §6.1 (job ownership, for contrast: ingest is not a job), §7 (the library indexer and its excludes). `docs/specs/2026-11-08-mobile-offline-editing-decisions.md` (*mob*): §1.4 ("Footage shot on the phone uploads to the server"), §2 "Assets" (the full BLAKE3 hash is required before phone footage uploads; the upload's gate is `ASSET_HASH_MISSING`). `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §5.7 (*core §5.7*: model v9 `location`, `fp2`, `contentHash`, the path grammar, probe and hash fill as built). Sub-project 6 §7.3 (*media §7.3*: capability URLs for media bytes).

**Branch:** implementation on `remote-ingest` from the integration branch `home/sp4c-edit-breadth` (read at `ee4bd5273`, 2026-11-28); this plan on `p5-plan-remote-ingest`. Each batch merges into `remote-ingest` green on Linux x86_64, and `remote-ingest` fast-forwards into integration after each batch (the controller's rule). Batch D's Task 12 runs the macOS and Windows rows.

**Depends on:** 5A, 5B (pairing, the device principal, DPoP, the remote listener), 5C-2 (only for the codes and capability conventions), schema 9 (arch-d40-schema9: `location`, `fp2`, `contentHash`, `asset.hash`, the hash marks), 7G Decision 9 (write-once content-named placement), 6B-1 Task 17 (media capability URLs). All built on integration. **Not waiting for:** sub-project 9 (the frontend) and sub-project 12 (mobile core): neither has a client in this repository yet, so the client half of this plan is the protocol, a reference client used by the tests, and the recorded capability rule (Task 10).

**Builds on, as built** (read on integration at `ee4bd5273`):
- **The HTTP front** (`apps/finisherd/src/http/front.ts`, 244 lines): `MAX_BODY_BYTES = 16 * 1024` (`front.ts:27`); JSON only (`isJson`, `front.ts:123`; 415 at `:183`); 413 by declared length or bytes read (`:187`); Host and Origin checks (`:168`, `:169`); routes keyed `"<METHOD> <path>"` (`makeFront`, `:129`), registered by `net/remote-wiring.ts:114` (`d.httpRoutes`) and `main.ts:253`. **Ingest chunks do not go through the front**: they use the media path below.
- **Media over HTTP** (`apps/finisherd/src/media/http.ts`, 337 lines; `upgrade.ts:161–166`, `media?: MediaRequestHandler`, routed before `onRequest` with the listener's own Host and Origin lists; a request whose token checks out leaves the unauthenticated pool and its header timeout but still counts against its address's `perAddress`; `server.maxConnections` adds `MAX_MEDIA_STREAMS`, `upgrade.ts:289`). Capability tokens (`media/cap-tokens.ts`, 215 lines): 32 random bytes base64url, held in memory as their SHA-256, bound to target and principal, `CAP_TTL_MS = 10 min` (`:25`), `MAX_CAP_TOKENS_PER_PRINCIPAL = 64` (`:27`), dropped on revocation through `Tickets.onDrop` (`auth/tickets.ts:150`).
- **DPoP and tokens** (`auth/dpop.ts:122` `DpopVerifier`, `:156` `verify`; `auth/device-tokens.ts:43` `check(token, jkt)`; `auth/token-http.ts:57` `prove`, `:104` `/auth/ws-ticket`). The replay cache holds at most **512 `jti`s per key** per nonce window (cp §5.3): a DPoP proof per chunk would cap a device near 512 chunks per window, which is why chunks ride a capability URL (Owner question 1).
- **The device principal** (`auth/devices.ts:358` `principalOf`: every scope, `projects: "*"`, `branches: "*"`, `human: true`); `isDevice` (`packages/contracts/src/principal-is.ts:34`); `PLATFORMS` (`packages/contracts/src/devices.ts:15`: `macos, windows, linux, ios, android, web, other`); scopes `SCOPES` (`packages/contracts/src/scope-names.ts:6–37`, 56 lines), `HUMAN_ONLY` (`:43`).
- **One revoke path** (`auth/revoke.ts:225` `revokeDevice`; `:229` `connections.revoke`, `:230` `tokens?.dropDevice`, `:232` `tickets.dropWhere`; deps `DeviceRevokeDeps` `:195`, built at `net/remote-wiring.ts:83`; the reset's bulk end at `env/descriptor.ts:185`).
- **Allowed roots for devices** (`chain/resolve.ts`, 555 lines: `ChainProjects` `:27`, `allowedRoots?()` `:49–54`, `probePath` `:313`, `txPaths` `:384`, `rootsOf` `:535`; wired at `handler-ctx.ts:175–180`; `PATH_NOT_ALLOWED` `crates/fin-errors/src/codes/auth.rs:158`, `chain/fixes.ts:113`). `asset.probe` takes an absolute, normalised `path` (`apps/finisherd/src/paths.ts:1–5`; rule `packages/contracts/src/rpc/media.ts:153`, resolve `["project", "branch", "probePath"]`); a device names server paths inside allowed roots (cp §5.7), which hold the folders of projects open here.
- **Probe and identity** (`apps/finisherd/src/handlers-asset.ts:86` `assetProbe`; `probe.ts:37` `probeFor`, `:103` `probeBeneath`): `crates/fin-probe/src/fingerprint.rs` (`fp2_reader` `:88`, `content_hash_reader` `:99`, 64 KiB samples `:24`); `CONTENT_HASH_MAX_BYTES = 256 << 20` (`crates/fin-probe/src/lib.rs:128`); above it the `media.hash` job (`jobs/kinds/media.hash.ts:71`, registered `server-kinds.ts:38`, settled by `media/hash-fill.ts`; hash marks `media/hash-marks.ts`). Model: `Asset.location` (`crates/fin-core/src/model/asset.rs:37`), `content_hash` (`:45`), `check_content_hash` (`:106`); `AssetLocation`, `AssetRoot` (`crates/fin-core/src/model/asset_location.rs:21`, `:34`), path grammar `fin_core::check_location_path` (core §5.7). `ASSET_HASH_MISSING` (`crates/fin-errors/src/codes/media.rs:183`).
- **Sniffing and limits** (`crates/fin-probe/src/place.rs`, 256 lines): `kind_of(head)` (`:58`: `media`, `image`, `svg`, `lottieTemplate`, `font`, `lut`, else unsupported), `max_bytes(kind)` (`:51`) from `packages/contracts/limits.json` (`assetMaxBytes`: media and image 2 GiB, svg and lottie 16 MiB), `type_unsupported` (`:77`), `stage` (`:210`).
- **Confined file access** (`crates/fin-probe/src/open.rs`, 591 lines: `open_beneath` `:102`, `open_root` `:117`, `folder_beneath` `:126` (one handle per component, no symlink or reparse point, Windows too), `create_in` `:164`, `mkdir_in` `:175`); `fin-node` `createBeneath`/`mkdirBeneath` with the root identity check (`crates/fin-node/src/create_beneath.rs:1–6`, #620). **Write-once placement:** `fin_store::fsio::place::place_hashed(from, dir, name, hash)` (`crates/fin-store/src/fsio/place.rs:101`; the no-replace chain, module docs `:1–17`; names must derive from the content), used by 7G's `assets/<stem>-<blake3:16>.<ext>` (`crates/fin-node/src/asset_place.rs:1–10`). In TS: `jobs/fsafe.ts` (`mkdirSafe` `:53`, `openMapped` `:98`), `fs-links.ts:25`.
- **Free space:** `media/space.ts:14` `freeBytes(path)` (`fs.statfs`), used by the export preflight (`media/preflight.ts:165`). No general quota setting exists.
- **control.db chains** (`apps/finisherd/src/control/migrations.ts:1–16`: per-area chains `control/migrations/<chain>/NNNN.ts`, `registerChain`, frozen once merged).
- **Feature modules** (AGENTS.md: a new RPC, error code or command goes in its feature module; generated indexes are never edited): RPCs and rules in `packages/contracts/src/rpc/<feature>.ts` (`RPCS`, `RULES`, e.g. `rpc/library.ts:9`, `:24`) → `packages/contracts/src/generated/rpc-index.ts`; handlers `apps/finisherd/src/<feature>/rpc.ts` `rpcHandlers` (e.g. `library/rpc.ts:255`) → `apps/finisherd/src/generated/handlers-index.ts`; codes `crates/fin-errors/src/codes/<feature>.rs` `CODES` → `codes/index_gen.rs`; all through `pnpm regen` (`scripts/gen-registries.mjs`).
- **Capabilities:** `CAPABILITIES = [...RPC_TAGS, ...SERVER_FEATURES]` (`apps/finisherd/src/server-rpc.ts:12`), sent in `server.hello`; `SERVER_FEATURES` (`packages/contracts/src/tx-commit.ts:26`); the environment descriptor carries them too (`packages/contracts/src/devices.ts:61`). `fin` reads them (`crates/fin/src/client.rs:370` `has_capability`).
- **Library indexer:** a project's `sources/` is scanned only when the project folder lies inside a library root (`crates/fin-library/src/exclude.rs:44` `PROJECT_SOURCES`, `listing.rs:64`); dot-files are excluded by default (cp §7); watching is `library/watch.ts:128` `Watches`.
- **No client UI in this repository:** `apps/` holds `finisherd` only; the one client is `fin` (local, `crates/fin`). There is no import button or file picker to hide yet (Task 10).
- **Files at or near the limit:** `apps/finisherd/src/main.ts` 566, `chain/resolve.ts` 555, `crates/fin-probe/src/open.rs` 591, `upgrade.ts` 416, `media/http.ts` 337.

**Architecture:**
- **`fin-probe`** (`src/ingest_place.rs`, new): `place_into_sources(project_root, root_identity, staged, name)`: opens the project root (`open_root`), reaches or makes `sources` with `folder_beneath`/`mkdir_in` (never a link, never a file under that name), copies the staged file into a dot-named temporary `.fin-ingest-<sessionId>.part` created exclusively (`create_in`), fsyncs, and places it write-once under its content name with `place_hashed`'s no-replace chain applied on the folder handle. Only plain names; the name comes from the content (Owner question 2).
- **`fin-node`** (`src/ingest/{mod,staging,finish}.rs`, new): `ingestOpen(dir, sessionId, bytes)`, `ingestWrite(sessionId, offset, chunk, chunkHash)` (pwrite at `offset` after the chunk's BLAKE3 checks, fsync, the running whole-file `blake3::Hasher` advanced), `ingestResume(sessionId, offset)` (after a restart the hasher is rebuilt from the staged prefix, on the libuv pool), `ingestFinish(sessionId, expected, projectRoot, rootIdentity)` (whole hash compared, `kind_of` and `max_bytes` checked, `fp2_reader` computed, placed through `fin-probe`), `ingestDiscard(sessionId)`.
- **`finisherd`** (`src/ingest/{api,rpc,store,http,quota,sweep,wiring}.ts`, new): the session store (control.db chain `ingest`), the RPC handlers, the chunk route `PUT /ingest/cap/<token>` and `HEAD /ingest/cap/<token>` beside the media route in `upgrade.ts`, quota accounting, the sweeper, and the hooks into the revoke path and project removal.
- **`packages/contracts`** (`src/rpc/ingest.ts`, `src/ingest.ts`): the RPC schemas and rules, the protocol constants (header names, chunk bounds), the settings schema `server.ingest`, the scope `project.ingest`.
- **`crates/fin-errors`** (`src/codes/ingest.rs`): the codes below.
- **Reference client and proof:** `scripts/e2e/ingest.mjs` (a paired fake device that uploads, is cut off, resumes, imports by location), the abuse corpus in `apps/finisherd/test/ingest/`.

**The protocol (the decided parts; open ones are Owner questions):**
1. `ingest.begin {projectId, name, bytes, contentHash, mtimeMs?}` (`project.ingest`, device only) → `{session, offset, chunkBytes, url, expiresAt, sessionExpiresAt}` or, when a file of that `contentHash` is already placed in this project's `sources/`, `{existing: {location, path, fingerprint, contentHash}}` and no session. `name` is the client's file name, used for the stem and extension only (checked as one `check_location_path` component). A begin by the same device for the same `(projectId, contentHash)` while a session is open returns that session (resume, not a second reservation).
2. `PUT /ingest/cap/<token>` with `Ingest-Offset: <n>`, `Content-Length: <len>` (`1 ≤ len ≤ chunkBytes`, the last chunk may be shorter), `Ingest-Chunk-Hash: blake3:<64 hex>`, body `application/octet-stream` → `204` with `Ingest-Offset: <n + len>`; the last chunk answers `202` with `Ingest-State: placing`. `HEAD /ingest/cap/<token>` → `204` with `Ingest-Offset`. A wrong offset is `409` with the current `Ingest-Offset`; a bad chunk hash `422` (`INGEST_CHUNK_HASH`) and nothing advances.
3. `ingest.resume {session}` → a fresh `url` (the 10-minute token is renewed only over the device's authenticated connection, so a revoked device cannot renew); `ingest.status {session}` → `{state: open | placing | done | failed, offset, bytes, result?, error?}`; `ingest.list {projectId?}` (the caller's own sessions only); `ingest.cancel {session}` (deletes the staging at once, frees the reservation).
4. `done`'s result is `{location: {root: {kind: "project"}, path: "sources/<name>"}, path: <canonical absolute path, for asset.probe>, fingerprint: "fp2:…", contentHash: "blake3:…", bytes}`. The client then calls `asset.probe {projectId, path}` and commits `asset.add` as for any file (no change to `asset.probe`'s contract; the probe reuses the ingest's hash, Task 7).

## Global Constraints

**Code**
- MIT. No new dependency: `blake3` is in the tree (`fin-probe`, `fin-store`, `fin-core`); no tus or upload library on either side. If one becomes necessary, the 7-day age rule and `pnpm check:dep-age` apply.
- **Primitive ops live only in `fin-core`:** this plan adds **no op and no model field**. Placement is file work, not project state; the import is the existing `asset.add`.
- **TypeScript model types are generated:** no new Rust model type crosses into TS; the RPC envelopes are Effect schemas in `packages/contracts` (as for every RPC).
- **Feature modules only:** the `ingest` RPCs, rules, handlers and codes live in their own files; `pnpm regen` updates the generated indexes; never edit them by hand. During a conflicted merge, `pnpm regen --merge`.
- **Migrations:** a new control.db chain `ingest`, step `0001` (if another branch has registered a chain of that name by merge time, the next free step of it at merge).
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500. `main.ts` (566), `chain/resolve.ts` (555) and `fin-probe/src/open.rs` (591) take no growth: ingest wiring goes in `ingest/wiring.ts`, called by one line of `main.ts`; `open.rs` is only called.
- **No hosts, users or absolute paths** in tracked text or fixtures; tests use temporary directories.

**Security (every task's review checks its rows)**
- **Untrusted input.** Every header, offset, length, name and byte of a chunk is hostile. Bounds are checked before reading a body (a declared length over `chunkBytes` is refused unread, as the front does); integers parse strictly (decimal, no sign, ≤ 2^53).
- **Ownership.** A session belongs to the device principal that began it; its capability token is bound to `{session, device}`. A token that is unknown, expired, revoked or for another session, and a session of another device in `ingest.status|resume|cancel`, all answer one **`INGEST_NOT_FOUND`** (HTTP 404, byte for byte the same), so nothing reveals another device's session. `ingest.*` from any principal but a device is `SCOPE_DENIED` (Owner question 5); `project.ingest` is in `HUMAN_ONLY`, so no agent or MCP credential ever holds it.
- **Containment.** Bytes are written only into the session's own staging file under `<server-data>/ingest/<sessionId>/` (made with `mkdirSafe`, checked no-link), and placed only into `<project folder>/sources/` reached by handles from the project root, never by a joined path; `sources` being a symlink, junction, file or reparse point refuses the placement (`INGEST_PLACE_REFUSED {reason}`); the project folder must lie inside the device's allowed roots at begin **and** at placement (cp §5.7), with the root identity recorded at begin compared on the open handle at placement (#620's `expect`). The client's `name` never reaches the file system as a path: it is checked as one component, and the placed name is derived from the content.
- **Integrity.** Each chunk's BLAKE3 is checked before the offset advances; the whole file's BLAKE3 must equal the declared `contentHash` before placement (`INGEST_HASH_MISMATCH`, the session fails and its staging is deleted); the placed file's `fp2` is computed from the placed bytes.
- **Type and size.** The first chunk's head is sniffed with `fin_probe::place::kind_of`; a type outside the probe's allow-list is `ASSET_TYPE_UNSUPPORTED` at once and the session fails. Per-kind caps follow `limits.json` for `svg` and `lottieTemplate`; `media` and `image` follow the ingest cap (Owner question 3).
- **Quota and disk.** Declared `bytes` are reserved at begin against the per-device and per-server caps and the disk headroom of the staging volume; placement checks the destination volume's free space. An abandoned session holds its reservation only until it expires.
- **Abandoned sessions.** Idle and absolute lifetimes (Owner question 4); a sweeper deletes expired sessions and their staging at start and every 10 minutes; at most 8 open sessions per device and 64 per server; a revoked device's sessions end in the revoke path; a session whose project is no longer known to the server is failed by the sweeper.
- **Slow and parallel abuse.** One request at a time per session (`409 INGEST_BUSY`); at most 4 chunk requests at once per device and `MAX_INGEST_STREAMS = 16` per listener (503 with `Retry-After`); a body that delivers less than 64 KiB over any 10 s window is cut (`STALL_MS`, as media), and the partial chunk is discarded (the staging file is truncated back to the offset).
- **Logs and audit.** Audit rows `ingest.begin|done|failed|expired|cancel {sessionId, deviceId, projectId, bytes, reason?}` without file names; the journal gets the code only. No token ever appears in a log line (the media pattern: tokens are kept as their SHA-256).

**Testing**
- `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e ingest`.
- Every refusal in "Security" has a named test; the abuse corpus (Task 11) runs over both listeners (loopback and the TLS remote listener in-process).
- Large files are made sparse or generated in the test; nothing over 1 MiB is committed.

## Batches

| Batch | Tasks | Needs | Branch | Can run beside |
|---|---|---|---|---|
| **A** Foundations: contracts, codes, scope, settings; the staging file; placement beneath the project; the store | 1–4 | integration (now) | `ri-a` | — (2, 3, 4 parallel after 1) |
| **B** The server: RPCs and quotas, the chunk route, finishing and import, lifecycle | 5–8 | A | `ri-b` | — (6 after 5; 7, 8 after 6) |
| **C** Clients and proof: the capability rule, the reference client and e2e, the abuse corpus | 9–11 | B (9 needs only Task 5) | `ri-c` | — (9 beside 10; 11 after 10) |
| **D** Validation and docs | 12 | A–C | `ri-d` | — |

**Shared files (serialise the commits that touch them):**
- `packages/contracts/src/scope-names.ts` (`SCOPES`, `HUMAN_ONLY`): Task 1 only.
- `apps/finisherd/src/upgrade.ts` (416 lines): Task 6 adds one optional `ingest?` handler beside `media?` and its stream count in `maxConnections`; nothing else.
- `apps/finisherd/src/auth/revoke.ts` (`DeviceRevokeDeps`): Task 8 adds one optional `ingest?` dependency called beside `tokens?.dropDevice` (`:230`); `net/remote-wiring.ts:83` and `env/descriptor.ts:185` pass it.
- `apps/finisherd/src/main.ts` (566): one call to `ingest/wiring.ts` (Task 5); later tasks wire through `wiring.ts`.
- `apps/finisherd/src/net/server-settings.ts`: Task 1 adds `server.ingest`.
- `packages/contracts/src/tx-commit.ts` (`SERVER_FEATURES`): untouched; detection is by RPC tag (Task 9).
- The specs: Task 9 and Task 12 only.

## Owner questions

1. **How chunks authenticate.** (a) **A session-bound capability URL** `PUT /ingest/cap/<token>`, minted by `ingest.begin`/`ingest.resume` over the device's authenticated WebSocket, 10-minute TTL, bound to `{session, device}`, dropped with the device (media §7.3's pattern, reversed); the body cap is the session's `chunkBytes`. (b) A DPoP proof and token on every chunk, as `/auth/ws-ticket`: the 512-`jti`-per-key replay cache (cp §5.3) then caps a device at about 512 chunks per nonce window (a 100 MB/s LAN at 16 MiB chunks needs about 3,700 per 10 minutes), so it needs a raised cap or very large chunks. (c) Binary WebSocket frames on the RPC connection: no new HTTP route, but large frames block the connection's other calls and the envelope caps messages at 1 MiB. **Recommendation: (a).** Chunk size: the server offers 16 MiB (`server.ingest.chunkBytes`, 1–64 MiB); every answer keeps the front's `Connection: close`, which the chunk size amortises.
2. **The placed file's name.** (a) **Content-named `<stem>-<blake3:16>.<ext>`** (7G Decision 9's convention for `assets/`), placed with `place_hashed`'s no-replace chain: write-once, collision-free, and a second upload of the same bytes dedupes to the same file. (b) The client's name, with ` (2)` suffixes on collision: friendlier in a file browser, but not write-once and racy across sessions. (c) Dated folders `sources/<yyyy-mm-dd>/<name>`. **Recommendation: (a).** The stem is the client's name sanitised (the path grammar's refusals replaced by `_`, cut to 120 bytes); the original name is kept in the session row and in the answer for the import's display name.
3. **Size and quota defaults** (settings `server.ingest {maxFileBytes, deviceBytes, serverBytes, reserveBytes, reservePercent}`). (a) **64 GiB a file, 128 GiB staged per device, 256 GiB staged per server, a disk headroom of max(10 GiB, 5 %)** after the reservation, on both the staging and the destination volume. (b) The asset limits of `limits.json` (2 GiB for media): too small for phone 4K footage. (c) No caps but the disk headroom. **Recommendation: (a);** `svg` and `lottieTemplate` keep their 16 MiB from `limits.json`. A device cannot change these (like `server.projectRoots`, cp §5.7): `settings.write` of `server.ingest` from a device is `PATH_NOT_ALLOWED {reason: deviceSettings}`.
4. **When an abandoned session expires.** (a) **48 hours after its last chunk, and at most 7 days after its begin.** (b) 24 hours idle, 3 days absolute: frees disk sooner, but a phone that uploads only on Wi-Fi and charging can miss a weekend. (c) 7 days idle, 30 days absolute. **Recommendation: (a);** both are settings (`idleHours`, `maxAgeDays`).
5. **Which principals may ingest.** (a) **Devices only** (the reserved "device-scoped media upload", cp §5.13); `local` and `console` import by path already. (b) Devices and `console` (an owner script over loopback). **Recommendation: (a);** tests pair a fake device in process, as 5B's do.
6. **A project folder in a sync or network folder** (arch §6.7). (a) **Place into its `sources/` like any other project** (staging stays server-local, so a sync client never sees a partial file; the dot-named temporary exists only for the final copy and the indexer and most sync clients skip dot-files). (b) Refuse ingest into such projects. **Recommendation: (a).**

## Batch A: foundations

### Task 1: Contracts, codes, scope, settings and the tracker — tier: sonnet — A

**Depends on:** nothing.

**Files:**
- Modify: the branch's `.work/` handoff file (this plan's path, batches, every task unticked) — **by the coordinator**, not by an implementer.
- Create: `packages/contracts/src/rpc/ingest.ts` (`ingest.begin|resume|status|list|cancel` schemas and `RULES`: scope `project.ingest`, resolve `["project"]` for `begin` and `list`), `packages/contracts/src/ingest.ts` (protocol constants: `INGEST_PATH = "/ingest/cap/"`, header names, `CHUNK_MIN`, `CHUNK_MAX`, `MAX_INGEST_STREAMS`, `STALL_MS`, the `IngestResult` and `IngestState` schemas), `crates/fin-errors/src/codes/ingest.rs`, `packages/contracts/src/ingest.test.ts`.
- Modify: `packages/contracts/src/scope-names.ts` (`project.ingest` in `SCOPES` and `HUMAN_ONLY`), `apps/finisherd/src/net/server-settings.ts` (`server.ingest` with Owner questions 3 and 4's defaults; a device's write refused), generated indexes through `rtk pnpm regen`.

**Codes:** `INGEST_NOT_FOUND` (3; HTTP 404), `INGEST_OFFSET {expected}` (4; 409), `INGEST_BUSY` (5; 409), `INGEST_CHUNK_HASH` (3; 422), `INGEST_HASH_MISMATCH {expected, actual}` (4), `INGEST_QUOTA {reason: file | device | server | disk, limit, needed}` (5; 507 on HTTP), `INGEST_TOO_MANY {limit}` (5), `INGEST_PLACE_REFUSED {reason: symlink | notAFolder | outsideRoot | rootMoved}` (7), `INGEST_EXPIRED` (3); `ASSET_TYPE_UNSUPPORTED` and `PATH_NOT_ALLOWED` reused.

**Failing tests first:** `ingest_rpcs_have_rules` (every `ingest.*` tag in `RULES`, scope `project.ingest`), `project_ingest_is_human_only`, `ingest_codes_registered` (each code in the generated catalogue with its exit and HTTP status), `begin_payload_refuses_bad_hash` (not `blake3:` + 64 lower hex), `begin_payload_refuses_bad_name` (empty, `/`, `..`, a control byte, over 255 bytes), `bytes_bounds` (0, negative, over 2^53), `settings_defaults`, `device_cannot_write_ingest_settings`.

- [ ] Tests → FAIL; implement; `rtk pnpm regen`; `rtk pnpm test -- contracts`, `rtk cargo test -p fin-errors`, `rtk pnpm gates` → PASS. **Commit** `feat(ingest): contracts, codes, scope and settings`.

### Task 2: The staging file and its resumable hash — tier: opus — A

**Depends on:** Task 1 (codes).

**Files:**
- Create: `crates/fin-node/src/ingest/{mod,staging}.rs`, `crates/fin-node/tests/ingest_staging.rs`; `packages/fin-node` bindings (`ingestOpen`, `ingestWrite`, `ingestResume`, `ingestDiscard`), regenerated `.d.ts`.

**Behaviour:** `ingestOpen(dir, sessionId, bytes)` creates `<dir>/<sessionId>/data` exclusively, no-follow, owner-only (0600 in 0700; owner-only ACL on Windows). `ingestWrite(sessionId, offset, chunk, chunkHash)`: refuses unless `offset` equals the committed offset and `offset + len ≤ bytes`; hashes the chunk and compares before any write; pwrites, fsyncs, advances the in-memory whole-file hasher, then returns the new offset. A failure after a partial write truncates back to the committed offset. `ingestResume(sessionId, offset)` rebuilds the hasher by reading the committed prefix (after a restart) and truncates anything past it. All on the libuv pool; at most one call per session at a time (a second is `INGEST_BUSY`).

**Failing tests first:** `write_in_order_advances`, `wrong_offset_refused_nothing_written`, `chunk_hash_mismatch_refused_nothing_advances`, `write_past_declared_bytes_refused`, `partial_write_truncated_back` (an injected I/O error after half a chunk), `resume_rebuilds_hasher` (whole hash after a resume equals one-pass BLAKE3), `resume_truncates_tail`, `staging_dir_link_refused` (the session folder replaced by a symlink before open), `staging_is_owner_only`, `concurrent_write_busy`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-node ingest`, `rtk cargo clippy -p fin-node -- -D warnings` → PASS. **Commit** `feat(node): ingest staging file with a resumable hash`.

### Task 3: Placement into `sources/` beneath the project root — tier: opus — A

**Depends on:** Task 1 (runs in parallel with Tasks 2–4 once Task 1 lands).

**Files:**
- Create: `crates/fin-probe/src/ingest_place.rs`, `crates/fin-probe/tests/ingest_place.rs`, `crates/fin-node/src/ingest/finish.rs` (binding `ingestFinish`).
- Modify: `crates/fin-probe/src/lib.rs` (`pub mod ingest_place`), `crates/fin-store/src/fsio/place.rs` only if the no-replace chain needs a variant on an open folder handle (additive; the existing callers' tests are the guard).

**Behaviour:** `ingestFinish(sessionId, expected, projectRoot, rootIdentity, name)`: finishes the hasher and compares with `expected` (`INGEST_HASH_MISMATCH`); sniffs the head (`kind_of`) and checks `max_bytes`; opens the project root and compares its identity with `rootIdentity` (`rootMoved`); reaches `sources` by handle, making it if missing (`mkdir_in`), refusing a link, junction, reparse point or non-folder; copies staging → `.fin-ingest-<sessionId>.part` created exclusively in that folder (a rename when the staging file is on the same volume), fsyncs file and folder, places it as `<stem>-<blake3:16>.<ext>` without replacing (an existing file of that name must hold the same bytes, else `InvalidData` as `place_hashed`), computes `fp2` from the placed file, removes the staging. Answers `{name, created, fingerprint, contentHash, bytes}`. A crash between copy and place leaves only a dot-named temporary, removed by Task 8's start sweep.

**Failing tests first:** `places_content_named`, `same_bytes_twice_dedupes` (`created: false`, one file), `sources_symlink_refused`, `sources_is_file_refused`, `ancestor_swapped_for_link_refused` (a component swapped between open and create), `root_identity_moved_refused`, `hash_mismatch_refused_staging_kept_for_discard`, `unsupported_type_refused` (an ELF head, a WOFF head), `svg_over_16mib_refused`, `temp_name_is_dotted_and_gone_after`, `cross_volume_copy` (a tmpfs staging dir where available, else skipped with a notice), `windows_reserved_stem_sanitised` (`CON.mp4` → `CON_-<hash>.mp4`), `fp2_matches_probe` (the answer's `fp2` equals `fin_probe::fingerprint` of the placed file).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-probe ingest_place`, `rtk cargo test -p fin-node ingest`, `rtk cargo test -p fin-store place` → PASS. **Commit** `feat(probe): place an ingested file write-once beneath sources`.

### Task 4: The session store (control.db chain `ingest`) — tier: sonnet — A

**Depends on:** Task 1 (runs in parallel with Tasks 2–4 once Task 1 lands).

**Files:**
- Create: `apps/finisherd/src/control/migrations/ingest/0001.ts` (the next free step of chain `ingest` at merge), `apps/finisherd/src/ingest/store.ts`, `apps/finisherd/test/ingest/store.test.ts`.

**Schema:** `ingest_sessions (id TEXT PRIMARY KEY, device TEXT NOT NULL, projectId TEXT NOT NULL, name TEXT NOT NULL, bytes INTEGER NOT NULL, contentHash TEXT NOT NULL, kind TEXT, chunkBytes INTEGER NOT NULL, offset INTEGER NOT NULL, rootIdentity TEXT NOT NULL, state TEXT NOT NULL, result TEXT, error TEXT, createdAt INTEGER NOT NULL, touchedAt INTEGER NOT NULL)`, unique `(device, projectId, contentHash)` among open sessions (a partial index), index `(device)`, `(projectId)`, `(touchedAt)`; `ingest_placed (projectId, path, contentHash, fingerprint, bytes, mtimeNs, PRIMARY KEY (projectId, path))` (Task 7's hash seed). Offsets are written once per acknowledged chunk (the chunk is fsynced first); `touchedAt` with it.

**Failing tests first:** `chain_registers_and_migrates`, `open_unique_per_device_project_hash`, `offset_only_grows`, `sums_reserved_by_device_and_server` (open and placing sessions; `bytes − 0`, not `bytes − offset`: the reservation is the declared size), `expired_query` (idle and absolute), `list_only_own`.

- [ ] Tests → FAIL; implement; `rtk pnpm test -- ingest/store` → PASS. **Commit** `feat(ingest): session store`.

## Batch B: the server

### Task 5: The `ingest.*` RPCs, ownership and quotas — tier: opus — B

**Depends on:** Tasks 2, 4.

**Files:**
- Create: `apps/finisherd/src/ingest/{api,rpc,quota,wiring}.ts`, `apps/finisherd/test/ingest/rpc.test.ts`.
- Modify: `apps/finisherd/src/main.ts` (one call to `wireIngest`), generated indexes through `rtk pnpm regen`.

**Behaviour:** `ingest.begin` checks, in order: the principal is a device (`SCOPE_DENIED` otherwise); the project exists and its folder is inside the device's allowed roots (the chain's `rootsOf`, as `project.open`'s `dir` check, cp §5.7); `name` and `contentHash`; an existing placed file of that hash in this project (`ingest_placed`, re-checked on disk by `fp2`) answers `{existing}`; an open session of the same `(device, project, hash)` is returned; else the caps: `bytes ≤ maxFileBytes`, open sessions ≤ 8 per device and ≤ 64 per server (`INGEST_TOO_MANY`), reservations ≤ `deviceBytes`/`serverBytes`, and `freeBytes(staging) − reserved ≥ bytes + reserve` (`INGEST_QUOTA {reason}`); then the row, the staging file (`ingestOpen`), the token (`IngestTokens`, a `CapTokens`-shaped class bound to `{session, device}`, TTL 10 min, dropped by `Tickets.onDrop`), the audit row. `resume`, `status`, `cancel` of a session not the caller's are `INGEST_NOT_FOUND`. Reservation checks and the insert run in one control.db transaction, so two parallel begins cannot both pass the last free byte.

**Failing tests first:** `begin_by_device_answers_url`, `begin_by_console_local_agent_refused`, `begin_outside_allowed_roots_refused`, `begin_same_hash_returns_same_session`, `begin_known_hash_answers_existing`, `begin_over_file_cap`, `begin_over_device_cap`, `begin_over_server_cap`, `begin_disk_headroom` (a fake `freeBytes`), `ninth_open_session_refused`, `parallel_begins_race_one_wins` (two begins for the last free bytes), `status_of_other_device_not_found`, `cancel_of_other_device_not_found`, `cancel_frees_reservation_and_staging`, `resume_renews_token_old_one_dies`, `list_only_own`, `capabilities_list_ingest_rpcs`.

- [ ] Tests → FAIL; implement; `rtk pnpm test -- ingest`, `rtk pnpm gates` → PASS. **Commit** `feat(ingest): begin, resume, status, list and cancel`.

### Task 6: The chunk route `PUT`/`HEAD /ingest/cap/<token>` — tier: opus — B

**Depends on:** Task 5.

**Files:**
- Create: `apps/finisherd/src/ingest/http.ts`, `apps/finisherd/test/ingest/http.test.ts`.
- Modify: `apps/finisherd/src/upgrade.ts` (optional `ingest?` handler before `onRequest`, beside `media?`; `maxConnections` adds `MAX_INGEST_STREAMS`), `apps/finisherd/src/ingest/wiring.ts` (both listeners).

**Behaviour, checked in order** (the media route's order): Host and Origin are the listener's (403); CORS preflight for an allowed origin only, exposing `Ingest-Offset` and `Ingest-State`, never credentials; method `PUT` or `HEAD` (405); the path is exactly `/ingest/cap/<token>` and the token is live and bound to a live session of a live device (one byte-identical 404 otherwise); `PUT` needs `Content-Type: application/octet-stream`, a strict `Content-Length` within `1..chunkBytes` and not past `bytes`, `Ingest-Offset` equal to the session's offset (409 with the current offset), `Ingest-Chunk-Hash` well formed (400); a declared length over the cap is refused unread (413) and the socket closed. The first chunk's head is sniffed before the write (`ASSET_TYPE_UNSUPPORTED`, the session fails). The body is read into one buffer of the declared length (≤ 64 MiB) with the stall rule, then `ingestWrite`. A token that checks out leaves the unauthenticated pool and its header timeout, but the socket keeps counting against its address's `perAddress`. Per device ≤ 4 chunk requests at once, per listener ≤ `MAX_INGEST_STREAMS` (503 `Retry-After: 5` before reading). Every answer has `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, `Connection: close`. The last chunk moves the session to `placing` and starts Task 7's finish in the background, answering 202.

**Failing tests first:** `put_in_order_to_the_end`, `head_reports_offset`, `bad_host_403`, `bad_origin_403_no_cors`, `unknown_expired_revoked_other_session_tokens_identical_404`, `token_in_query_or_extra_segment_404` (`/ingest/cap/<t>/x`, `%2e%2e`), `wrong_offset_409_with_current`, `declared_length_over_cap_refused_unread`, `length_past_bytes_refused`, `body_shorter_than_declared_discarded`, `chunk_hash_mismatch_422_offset_unchanged`, `non_octet_stream_415`, `first_chunk_unsupported_type_fails_session`, `slow_body_cut_and_discarded`, `second_concurrent_put_busy`, `fifth_device_stream_503`, `listener_stream_cap_503`, `headers_never_carry_token`, `remote_listener_over_tls` (in process, `forceTls`).

- [ ] Tests → FAIL; implement; `rtk pnpm test -- ingest`, `rtk wc -l apps/finisherd/src/upgrade.ts` (≤ 600) → PASS. **Commit** `feat(ingest): the chunk route`.

### Task 7: Finishing, placement and import by location — tier: opus — B

**Depends on:** Tasks 3, 6.

**Files:**
- Create: `apps/finisherd/src/ingest/finish.ts`, `apps/finisherd/test/ingest/finish.test.ts`.
- Modify: `apps/finisherd/src/handlers-asset.ts` or `apps/finisherd/src/media/hash-marks.ts` (one seam: a probe of a file recorded in `ingest_placed` with the same size, mtime and `fp2` takes its `contentHash` instead of hashing again or queueing `media.hash`), `apps/finisherd/src/ingest/wiring.ts`.

**Behaviour:** `finish(session)`: re-checks the project folder against the device's allowed roots (the device may have lost reach, or the project moved); checks the destination volume's free space (`INGEST_QUOTA {reason: disk}`); calls `ingestFinish`; on success records `ingest_placed`, sets `done` with the result (Protocol item 4), audits `ingest.done`; on failure sets `failed {code}`, discards the staging, audits `ingest.failed`. A finish interrupted by a restart is re-run at start (`placing` rows; the placement is idempotent by content name). Then the existing import works unchanged: `asset.probe {path}` answers `location {root: project, path: "sources/<name>"}` and, for any size, the ingest's `contentHash`; `tx.commit` `asset.add` passes the device's `txPaths` check (inside the project folder).

**Failing tests first:** `finish_places_and_answers_location`, `probe_after_ingest_names_project_location`, `probe_reuses_ingest_hash_above_256mib` (a sparse 300 MiB file; no `media.hash` job queued), `probe_rehashes_if_file_changed` (mtime or size moved: no reuse), `asset_add_by_device_commits`, `asset_hash_missing_gate_passes` (`fin_core::assets_without_hash` empty after the import), `reach_lost_before_finish_fails`, `disk_full_at_destination_fails_and_discards`, `hash_mismatch_fails_and_discards`, `restart_while_placing_resumes`, `library_under_root_sees_placed_file_not_temp` (a project inside a library root: the indexer lists the placed file and never the `.fin-ingest-*` temporary).

- [ ] Tests → FAIL; implement; `rtk pnpm test -- ingest`, `FIN_REQUIRE_SERVER=1 rtk cargo test -p fin-node` → PASS. **Commit** `feat(ingest): finish into sources and import by location`.

### Task 8: Lifecycle: expiry, revocation, unknown projects, start sweep — tier: opus — B

**Depends on:** Task 6 (parallel with Task 7).

**Files:**
- Create: `apps/finisherd/src/ingest/sweep.ts`, `apps/finisherd/test/ingest/sweep.test.ts`.
- Modify: `apps/finisherd/src/auth/revoke.ts` (`DeviceRevokeDeps.ingest?`, called beside `tokens?.dropDevice`), `apps/finisherd/src/net/remote-wiring.ts:83` and `apps/finisherd/src/env/descriptor.ts:185` (pass it). (There is no project-delete RPC: `project.*` has `create`, `open`, `close`, `list` and maintenance calls only.)

**Behaviour:** the sweeper runs at start and every 10 minutes: sessions idle past `idleHours` or older than `maxAgeDays` become `expired` (audited), their staging deleted and reservation freed; `done` and `failed` rows are kept 7 days for `status`, then deleted. At start it also deletes staging folders without a row, rows whose staging is gone (failed `INGEST_EXPIRED`), and `.fin-ingest-*.part` temporaries in the `sources/` of projects whose row is not `placing`. A revoked device (owner revocation, `auth.revokeSelf`, `env.reset`, a rotation: the one path) has its sessions ended and staging deleted before the revoke returns; a chunk request in flight is cut (its socket closed, as media streams). A session whose project `project.list` no longer knows is failed `INGEST_NOT_FOUND` by the sweeper; closing a project does not end its sessions (the finish re-checks reach). The sweeper never follows links when deleting (`checkTree` before removing a staging folder).

**Failing tests first:** `idle_session_expires_and_frees_reservation` (fake clock), `absolute_age_expires_active_session`, `done_rows_pruned_after_7_days`, `revoke_ends_sessions_and_cuts_inflight_put`, `env_reset_ends_all_sessions`, `rotation_ends_all_sessions`, `unknown_project_session_failed`, `closed_project_session_survives`, `start_sweep_orphan_staging`, `start_sweep_orphan_row`, `start_sweep_temp_in_sources`, `sweep_does_not_follow_planted_link` (a staging folder replaced by a link to a victim folder: the victim survives), `abandoned_session_cannot_be_written_after_expiry` (its token 404s).

- [ ] Tests → FAIL; implement; `rtk pnpm test -- ingest auth` → PASS. **Commit** `feat(ingest): expiry, revocation and the start sweep`.

## Batch C: clients and proof

### Task 9: The capability rule: clients hide import until ingest lands — tier: sonnet — C

**Depends on:** Task 5.

**Files:**
- Modify: `packages/contracts/src/ingest.ts` (`INGEST_CAPABILITY = "ingest.begin"` and `canImportRemotely(capabilities, platform)`: true for `macos | windows | linux` desktop shells on loopback, and for `ios | android | web | other` only when the capability is listed), `packages/contracts/src/ingest.test.ts`; `docs/specs/2026-11-08-mobile-offline-editing-decisions.md` §2 (the rule, under "5B"), `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` §5.13 (the reserved upload, now designed: points to this plan).

**Where the rule lives:** there is no phone or web client in this repository (`apps/` holds `finisherd` only), so no UI is changed here. The rule is the contract function above, which sub-project 9's web client and sub-project 12's phone client call before showing any import, add-media or "import from camera roll to server" command: hidden unless `server.hello.capabilities` lists `ingest.begin` (arch D39, client-contract D-6). A desktop shell on the server's own machine imports by path as today. `fin` is local and unchanged.

**Failing tests first:** `remote_platforms_need_capability`, `desktop_loopback_imports_by_path`, `capability_name_is_an_rpc_tag` (`INGEST_CAPABILITY` is in `RPC_TAGS`, so it is in `CAPABILITIES`).

- [ ] Tests → FAIL; implement; edit the two spec notes; `rtk pnpm test -- contracts` → PASS. **Commit** `feat(contracts): the remote import capability rule`.

### Task 10: Reference client and the e2e scenario — tier: sonnet — C

**Depends on:** Tasks 7, 8 (parallel with Task 9).

**Files:**
- Create: `scripts/e2e/ingest.mjs` (a fake device: pairs in process, computes BLAKE3 of a generated 40 MiB file, `ingest.begin`, uploads 16 MiB chunks, is cut off mid-chunk, restarts the server, `HEAD`, `ingest.resume`, finishes, polls `status`, `asset.probe`, `tx.commit` `asset.add`, reads the asset back with `fin asset ls`), registered in the e2e runner.

**Failing tests first:** the scenario's steps as assertions: `uploaded_bytes_match`, `resume_after_server_restart`, `second_upload_of_same_bytes_is_existing`, `asset_location_is_project_sources`, `content_hash_set`.

- [ ] Scenario → FAIL (before wiring); implement; `rtk pnpm e2e ingest` → PASS. **Commit** `test(ingest): resumable upload and import e2e`.

### Task 11: The abuse corpus — tier: opus — C

**Depends on:** Task 10.

**Files:**
- Create: `apps/finisherd/test/ingest/abuse.test.ts` (both listeners).

**Cases (each a named test):** `token_guessing_rate` (1,000 random tokens: all 404, no session touched, timing of known vs unknown within noise), `replayed_chunk_after_advance_409`, `overlapping_offsets`, `interleaved_two_devices_one_project` (no cross-write), `huge_declared_bytes_refused_at_begin`, `many_tiny_chunks_rate` (1-byte chunks are refused: `chunkBytes` floor except the last), `begin_flood_hits_open_cap`, `cancel_race_with_put` (cancel during a write: staging gone, the write answers 404), `revoke_during_finish` (placement completes or is discarded, never a half file in `sources/`), `symlink_planted_in_sources_during_upload`, `project_folder_moved_during_upload` (`rootMoved`), `staging_filled_by_abandoned_sessions_expires` (fake clock), `name_injection` (`../x`, `a/b`, `C:x`, NUL, RTL override, 4 KiB name: refused or sanitised, never a path outside `sources/`), `content_type_confusion` (an HTML/SVG upload is placed only as a file; never served back as a document).

- [ ] Tests → FAIL where the code is missing a guard (fix it in the owning module, with its own test there); `rtk pnpm test -- ingest` → PASS. **Commit** `test(ingest): abuse corpus`.

## Batch D: validation and docs

### Task 12: Cross-platform validation and the spec's as-built notes — tier: sonnet — D

**Depends on:** Tasks 1–11.

**Files:**
- Modify: `docs/specs/2026-11-01-finisher-architecture-design.md` §20 (an *As built* line under "Remote ingest" naming the protocol, the codes, the settings and this plan), `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` (a short ingest subsection under §5: RPCs, route, limits, lifecycle), `README` or `docs/` operator notes for `server.ingest`.

**Failing tests first:** none new (validation and docs); every row below reruns Tasks 2–11's tests on its OS.

**Steps:**
- [ ] macOS arm64 and Windows 11 x64: `rtk cargo test -p fin-probe ingest_place`, `-p fin-node ingest`, `rtk pnpm test -- ingest`, `rtk pnpm e2e ingest` (Windows: the no-replace placement, reparse points as `sources`, owner-only staging ACLs; macOS: `renamex_np`, APFS clones not used). Record the results, with the commit, in the spec's as-built line; a failure is fixed in this branch before merge.
- [ ] Linux on a project folder on an SMB or NFS mount (the no-replace chain's fallback, arch §6.7) where a validation host has one; else recorded as not run.
- [ ] `rtk pnpm gates`, `rtk node scripts/check-commit-messages.mjs` → PASS. **Commit** `docs(spec): remote ingest as built`.

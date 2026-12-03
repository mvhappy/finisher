# Finisher — Architecture Design

- **Status:** revision 3 (post-spike). Incorporates the Fable review (B1–B5, I1–I15), the NAS/cloud-folder requirement and the spike results (§27).
- **Date:** 2026-11-02
- **Scope:** Top-level architecture for the Finisher rewrite. Every numbered sub-project in §24 gets its own spec → plan → implementation cycle. This document fixes the boundaries between them.
- **Predecessor:** `video-creater` (working name, now the legacy reference app).
- **Amended 2026-11-07:** the owner decisions for sub-projects 5–8 (each sub-project spec's "Owner decisions (2026-11-07)" section) change D7, D8, D13, D14, D28, D30, D31 and D34 and add D35 and D36; §8, §12.1, §14, §15, §16, §18, §21, §21.1 and §26 follow them. **Follow-up decisions of the same day** (local models for the built-in agent, Landlock-disabled hosts, proxy encoders, the desktop shell's ffmpeg) change D10, D13, D30 and D36 and §8.2, §8.4 and §18.
- **Amended 2026-11-17 (owner): hardware export encoders.** D13, §12.1 and §18's codec-patents line: an export uses a hardware encoder that passed a quality check on that machine, else software; a template can force software. This reverses the OS-vendor-only export rule of 2026-11-07 (sub-project 6 decision 9). Plan: sub-project 6E, Batch J.
- **Amended 2026-11-19 (owner): architecture audit decisions.** D38–D55 join the decision log and mark D5, D7, D8, D12, D14, D15, D16, D18, D21, D24 and D28; §4, §5, §6.2–§6.7, §7, §8.1, §8.2, §8.5, §9, §11, §12.4, §12.6, §14, §16, §17, §19, §20, §24 and §27 items 24 and 26 follow them.

---

## 1. Product

Finisher is a commercial, agent-first video editor for creators. It ships to external users from day one, has an open MIT core, and is designed for optional paid hosted services.

**First excellent use case:** short-form social video (TikTok / Reels / Shorts).

**Signature workflow:** point Finisher at a media library (local disk, NAS or cloud-synced folder) and let agents "cook" videos from it. The agents index the footage, find moments, build candidate edits on branches in parallel, self-review them, and hand you finished drafts.

**First-release (v1) features**
1. Media libraries on local disk, NAS and cloud-synced folders, with background indexing (§6.7, §13).
2. Transcript editing with styled, animated, word-accurate captions.
3. Long → shorts clip finder, using transcript, scenes, loudness and semantic search.
4. Auto-reframe 16:9 → 9:16 with subject tracking.
5. Lottie graphics from a **template library with slots**.
6. Reviewer: deterministic QA gate, critic loop (optional per run), review markers, shareable review page.
7. Clients: Electron desktop (macOS, Windows, Linux) and web client; headless server on all three OSes.
8. Agents: **Codex (bundled)** and **Claude Code (user-installed)**, plus the built-in agent loop on user API keys.
9. Plugins: full plugin system, with bundled plugins plus local-folder registries (a git registry is a local folder the user pulls).

**Deferred after v1:**
- public signed registry (the protocol is designed in v1);
- raw agent-authored Lottie;
- background-removal plugin (the `mask` primitive ships in v1);
- mobile companion;
- hosted cloud;
- real-time multi-user co-editing (interfaces prepared);
- a Finisher-built FFmpeg plugin (interface only).

**Reference products**
- **T3 Code:** server/client split, pairing, environments, cloud accounts, conversation rendering. Its architecture is mirrored (§16).
- **Uncut:** independent critic on rendered frames, capped rounds, review page with timecode comments, agent skills and rubrics. Borrowed under its MIT licence.
- **Palmier Pro:** review markers (`open/review/resolved`); agent operating a real timeline.
- **CapCut:** frontend UX/UI quality, magnetic timeline, caption and template ergonomics.

---

## 2. Decision log

| # | Area | Decision |
|---|---|---|
| D1 | Audience | Product for creators from day one; paid hosted features later |
| D2 | Content focus | Short-form social first |
| D3 | Codebase | New repo (this one); legacy `video-creater` stays in place as read-only salvage reference |
| D4 | Server platforms | macOS, Windows, Linux (including NAS/Docker) |
| D5 | Collaboration | Async sharing first; foundation for multi-user editing *(amended 2026-11-19, owner, D38: hosted multi-user editing happens inside an org's cell, one `finisherd` per org; the open core has no tenant dimension)* |
| D6 | Deployment | Local by default (embedded in desktop); remote/headless optional |
| D7 | Agents | Agent CLIs as providers: Codex bundled (Apache-2.0), Claude Code user-installed (not openly licensed), each signed in by the user through the CLI's own flow; plus a built-in loop on the user's OpenRouter key (D30) *(amended 2026-11-19, owner, D52: the CLIs are local-only providers; in the cloud the provider is the built-in loop behind the `ModelGateway` interface)* |
| D8 | Plugins | First-class, out-of-process, any language, ~~JSON-RPC~~ *(corrected 2026-11-19, owner, D46)* on the `fin-jobs` NDJSON job envelope as built in 8B (§27 item 24), with a plugin-protocol version of its own and named handles instead of host paths; the public API is a curated re-export and the host upcasts older plugins' ops (D45); registry protocol from day one. Third-party code plugins are allowed from the start, before sub-project 7C's OS sandbox: installing one shows a high-risk warning, its permissions need a person's explicit approval, and nothing auto-updates; the env allow-list, no credentials, brokered egress and the in/out rules apply throughout, and the plugin sandbox profile is enforced automatically once 7C lands (§14.4) |
| D9 | Server language | Hybrid: TypeScript/Effect 4 control plane + Rust edit domain and media |
| D10 | Desktop shell | Electron, **final**, shipped with Electron's **open-codecs ffmpeg** (no H.264 or AAC implementation inside it). The shell stays thin: no domain logic, and the client is the same web app the browser loads. **Decided (owner, 2026-11-18; Gitea #197):** Tauri 2's system webviews lack WebGPU on Linux (WebKitGTK) and Element Timing on macOS (6F's scheduler), and one pinned Chromium keeps 6F parity and plugin-panel isolation reproducible. Reviewed again when Tauri v3 with its CEF runtime is stable. Spikes required before sub-project 9's design are listed in §24 |
| D11 | Rendering | One Rust/wgpu compositor, native for export and WASM/WebGPU for preview |
| D12 | Timeline model | Own versioned model, OTIO-shaped, native `.otio` adapters *(amended 2026-11-19, owner: versioned in additive or breaking steps, D39; masks, transitions and generator items open to plugin packs, D47)* |
| D13 | Codecs | Decode through OS/hardware codecs plus royalty-free software (AV1/VP9; AAC on Linux through symphonia). Export of H.264 through the encoders the OS or the GPU driver provides: ~~only **OS-vendor encoders** (VideoToolbox; Microsoft's own H.264 encoder MFT), never GPU-vendor encoders~~ *(amended 2026-11-17, owner)* a hardware encoder (a GPU vendor's MFT, Microsoft's AVC DX12 encoder, VideoToolbox's hardware encoder) once it has passed a PSNR/SSIM quality check on that machine, else software (Microsoft's H.264 MFT, VideoToolbox's software encoder where the OS has one); a template can force software. QA renders follow exports; mattes keep the 2026-11-07 rule. Internal preview proxies, which are never distributed, may use any hardware encoder, GPU-vendor ones included. No H.264 code of Finisher's own. Elsewhere AV1, or H.264 through the codec plugin. No built-in HEVC export template: HEVC export only through a plugin. AAC export on Linux through vendored vo-aacenc. **No LGPL/GPL in Finisher's code**; Electron's bundled ffmpeg is a **provisional** exception that affects the desktop app only; the desktop shell is decided in sub-project 9 (§18). Patents: counsel (§26) |
| D14 | Agent edits | Live draft branches + review/merge. An `auto` session may merge into `main` only under a per-project owner policy: off by default, enabled by a human-only setting, merging only when the QA gate and the critic pass, every merge audited (§8.3) *(amended 2026-11-19, owner, D42: review items, rollback, budgets and auto-merge gates are per author within a branch)* |
| D15 | State model | Server-authoritative append-only op log with branches *(amended 2026-11-19, owner, D41)*. *As built (2026-11-26, #303, #688):* a write that carries `seenRev` is judged over `(min(seenRev, baseRev), head]` and refused `CONFLICT` when a compared record (another author's, or an own record the judge compares like it) changed what it touches, or when its rebase would change its ops (sub-project 4 §4.3); every read of branch state answers its rev, and an eligible read (sub-project 7 §11.2: online, the server advertises `tx.seenRev`, the answer's generation matches and the acknowledgement can advance it; `fin context` never moves it) moves the read cursor, `fin look`, `listen`, `log` and `fonts ls --pinned` among them (sub-project 7 §11.2) |
| D16 | CLI | `fin`: agent-only, a thin client, the primary agent interface; MCP is a thin adapter *(amended 2026-11-19, owner, D54: the command registry is the contract: stable ids, aliases with a deprecation window, declared output schemas)* |
| D17 | Graphics | Lottie templates with slots (v1); raw Lottie later; native caption engine |
| D18 | Parallelism | Multiple agents in parallel on separate branches *(amended 2026-11-19, owner, D42, D43: or as co-writer sessions of one branch; provider-native subagents run under their parent session)* |
| D19 | Clients | Electron + web (v1); mobile later |
| D20 | Licence | MIT (core, SDKs, protocol) |
| D21 | Cloud code | Private `finisher-cloud` repo; additive only *(amended 2026-11-19, owner, D38: to run a cell the cloud binds the seams of D38; the product-level extension points of §5 are unchanged)* |
| D22 | Agent artifacts | Agents write to `workspace/`; canonical state changes only via ops |
| D23 | T3 Code reuse | Reference + frozen vendored slices, not a fork |
| D24 | Rust/TS boundary | Rust owns the edit domain; TS owns orchestration and non-edit state; plugins cannot add primitive ops *(amended 2026-11-19, owner, D47: primitive ops stay kernel; analysis artifact kinds, transitions, masks and generator items open to plugin packs)* |
| D25 | Timeline UI | `dnd-timeline` + `@dnd-kit/core` (from legacy) |
| D26 | Skills / critic | Borrowed from Uncut (MIT, attributed) |
| D27 | Storage | NAS and cloud-synced folders are first-class for media and projects; SQLite never lives on network or synced storage (§6.7) |
| D28 | Providers v1 | Claude Code via the user-installed `claude` CLI in stream-JSON mode (Agent SDK not bundled); Codex app-server bundled, T3's client vendored. The user signs in to each unmodified CLI through the CLI's own flow (subscription or API key); Finisher never copies, stores or intermediates CLI credentials (§8.2) *(amended 2026-11-19, owner, D52: both CLIs are local-only providers)* |
| D29 | Library indexing | Semantic embeddings run locally by default (SigLIP2 via ONNX); opt-in cloud embeddings (Gemini/Qwen) per library come after v1 (sub-project 8 spec §1.3) |
| D30 | Built-in agent APIs | **One OpenAI-compatible adapter** in v1, with two presets (owner decision, follow-up of 2026-11-07): **OpenRouter**, on a key the user pastes (the only agent-provider credential Finisher stores; the fal.ai generation key is the other pasted key, §14.3), and **local** (Ollama, LM Studio or a user-supplied OpenAI-compatible base URL), which needs no API key. Loopback URLs are allowed for the built-in agent only, because it runs in `finisherd` and needs no sandbox egress change. The direct Anthropic (Messages) and OpenAI (Responses) adapters are not in v1 |
| D31 | Minimums | macOS 26+ on Apple Silicon (raised from 14 by the owner, 2026-11-18); **Windows 11** x64 with a WebGPU-capable GPU (Windows 10 is not supported); Linux glibc 2.35+ and **kernel 6.2+** (Landlock ABI 3 or later), for desktops and for hosts of the server's Docker image alike: Ubuntu 22.04's stock 5.15 kernel and Debian 12's 6.1 are below it. Intel Macs are not supported (D36). The macOS hardware minimum is the owner's MacBook Air (Mac16,12; Apple M4, 10-core CPU; 24 GB) (owner, 2026-12-03): older Apple Silicon Macs may run, but are not supported or tested at this point |
| D32 | Distribution | Direct download + auto-update: notarised DMG, signed Windows installer, AppImage/deb/rpm, Docker image for the server. No app stores in v1 |
| D33 | Internationalisation | i18n-ready from the first commit, English-only at launch: every user-facing string is an ICU message in a catalogue, never a literal; translations are added later without code changes (§17.1). UI language and content language (transcripts, captions, generated text) are separate settings |
| D34 | Diagnostics and training data | One versioned event envelope (types in `fin-core`, one closed payload enum, TS generated) written to a local, append-only, size- and age-capped journal in `<server-data>/events/` by `finisherd` only, with content-addressed blobs whose lifecycle follows the entries that reference them. Two purposes with separate consent: **diagnostics** (metadata only, edit outcomes included; on by default everywhere with an opt-out) and **training** (adds user and model content, edit intents and LLM traffic; only after an explicit opt-in by a person, never from `fin`; closed-model outputs may be training targets, every example carries its model provenance, and counsel must clear the first training run and the first upload); a per-project `collect: never` flag in `finisher.project.json` binds every collaborator; env overrides; off means nothing is recorded. Every payload field is classed `meta`, `scrubbed` or `content`; paths, host details and free-form names are never stored raw. Events link to the op log by `txId` and actor. No upload until a later sub-project; the upload view (`export --as-upload`) fixes what it may ship, and the dataset builder runs locally (§21.1) |
| D35 | Node runtime | `finisherd`, `fin` and the repository's tooling target the **Node LTS that the app bundles as its own signed binary**. **Decided (owner, 2026-11-18; Gitea #197):** Electron's embedded Node is not used for the server, and Electron's `runAsNode` fuse is turned off (Electron 46 embeds Node 26, and Electron's guidance is to disable `runAsNode`). Desktop, headless and Docker run the same Node binary, so the server the desktop starts is the server CI tests. Only APIs present in that Node LTS are used, `node:sqlite` included. **Node 26.13.1 LTS** (pinned in `.node-version`): spike (c) on macOS, 2026-11-28, #245, §24; the repository moved to it on 2026-11-28. *(Superseded: the 2026-11-08 position, Node 24 as the major Electron embeds, with the server started as an `ELECTRON_RUN_AS_NODE` child.)* |
| D36 | Platform changes (2026-11-07) | **Windows 11 only** (Windows 10 22H2 dropped: sub-project 6 decision 9) and **Linux kernel ≥ 6.2** (sub-project 7 decision 3). Every supported Linux host therefore has Landlock ABI 3; sandbox fallbacks and partial-ABI code paths that existed only for older kernels are gone. A supported kernel with Landlock disabled (not built in, or left out of the boot `lsm=` list) is still supported (owner decision, follow-up of 2026-11-07): **everything runs** (agents, hooks, media workers and plugins), unconfined, each profile with a persistent status warning (`server.status` and `fin status`) and a diagnostics event. Nothing is refused and there is no override setting (sub-project 6, 7 and 8 specs). NAS and cloud folders used as storage (D27) are unaffected; a NAS that runs the server's Docker image must meet the kernel minimum. D31 carries the result |
| D37 | Engineering stance (owner, 2026-11-18) | **Build what is best long term, not what is fastest.** When a better architecture shows up, because something was not foreseen, we redesign and rewrite the parts already built rather than keep a weaker design to ship sooner. **Agents are not limited unless it is really needed:** restrictions on what an agent may do need a concrete reason, not caution alone (applied in sub-project 7 §8.6.5 O3, O11). |
| D38 | Cloud shape (owner, 2026-11-19) | **Cells.** The hosted cloud runs one `finisherd` per org; per-project SQLite stays, and the open core has no tenant dimension. To run a cell the cloud binds these seams (§5): a **segment store** (project-folder I/O; object storage in the cloud), a **lease authority**, a **media blob store**, a **job-input materialiser** (worker placement), **`ModelGateway`** and **identity** (who the subject is and which scopes it holds). D21's "additive only" is defined against this list for running a cell; `Metering`/`Entitlements`, `ShareService`, `ConnectRelay` and the frontend extension slots stay as §5 lists them. Supersedes §5's "Postgres + object storage, multi-tenant" store row |
| D39 | Versioning (owner, 2026-11-19) | **Additive or breaking steps.** A model or schema step is *additive* (an older reader keeps working: unknown ops, fields, union and enum members are tolerated, and preserved where the reader does not need them) or *breaking* (refused with an "update needed" error that names both versions, never reported as damaged history). Every reader (server, `fin`, WASM client, plugin SDK, mobile) tolerates unknown union and enum members on streams. The client protocol is negotiated as a min/max range the client states in its hello. The plugin host API gets a feature id per catalogue row: a plugin declares the features it requires, the host announces the ones it has; semver majors remain for removals, and a model bump no longer forces a host-API bump. Additive steps get no version-only DB migration whose only purpose is to lock out older binaries (§4, §6.6, §14.4, §16). *Built (2026-11-24, arch-d40-schema9, #298):* each step's class is in the upgrade tables (model and DB); every step so far, 8 → 9 included, is breaking. Records carry the floor `minSchemaVersion`, snapshots `minModelSchemaVersion`, the project file `minSchemaVersion`, each omitted when it equals the version. A newer value whose floor the reader meets is read in part and leaves its branch read-only; the DB refuses only on `minReaderVersion` (§6.6). *Design (2026-11-24, #637):* the reader floor travels with the data on the wire as in storage: `minSchemaVersion` on each served record, `minModelSchemaVersion` in a served snapshot, omitted when equal to the version (a record at or below the server's version is served decoded at that version, so with that version's floor). *Built (2026-11-25, #571):* the first sanctioned pre-release breaking pass over `fin`'s and the RPCs' output shapes, item by item in §9 (rule 12, declared outputs). *Built (2026-11-25, #771; owner ruling 2026-11-25):* the **second sanctioned pre-release breaking pass**, with #740's typing: the media job results' keys whose types clashed with another output's, renamed as the answer leaves (stored job results, the capability cache and probe results keep the worker's names), old → new: `look`'s stills `file` → `path` and `plan` → `planDigest`; a GPU adapter's `device` → `deviceId` (`look`'s `adapter`, `media caps`' `gpu`); a job's diagnostics' `resolution` → `resolutionClass` (`look`'s and `listen`'s `stats.media`, as `media probe`'s since #571); `listen`'s statistics `range` → `loudnessRange` and `clipped.firstAt` → `clipped.firstPosition` (a timeline position, never `…At`), a `STRETCH_EXTREME` note's `speed` → `itemSpeed`; `media caps`' codec rows' `profile` → `codecProfile`, an encoder's `exportQuality.guidance` → `qualityGuidance`; `media probe`'s (and `asset reprobe --deep`'s) `hdr.mastering.primaries` → `displayPrimaries`; `render --json`'s `templateRef.version` → `templateVersion`, `video.profile` → `codecProfile`, `video.encoder` and `audio.encoder` → `encoderName`, `audio.rate` → `sampleRate`, `audio.loudness`' `before`, `after` and `target` → `measuredBefore`, `measuredAfter` and `loudnessTarget` (each measurement's `range` → `loudnessRange`), `digests.plan` and `digests.mix` → `planDigest` and `mixDigest`; the `media.render` and `media.capabilities` RPCs answer these and #571's `fin` names too (`dimensions`, `templateRef`, `workerInfo`; #740 review B1, so the RPC and `fin` read alike); nothing else changed (§9 rule 12) *Design (2026-11-26, #637):* every DB step so far is breaking, so no older binary writes a database whose derived tables it does not know. The first additive DB step that adds a derived table must, in the same change: (a) install stale-marking (e.g. triggers on each table it is computed from, marking it on every insert, update and delete, whichever binary makes them) in the step's migration and in `db::init`'s schema for fresh and rebuilt databases; (b) catch marked tables up from the log right after `migrations::migrate` in the open path, before the import pass and the lease attempt; (c) clear a mark only in the write that maintains the table, in that write's own transaction and after catching up at its start, so a mark another connection set is never cleared unread; (d) say what a newer binary that has the project open does while an older one writes (e.g. catch up before serving the table once another connection committed, by `data_version`) and what read-only readers do with a marked table (compute from the log, or report it stale). `fin-store`'s migrations test asserts every step is breaking and points here. Likewise, changing how an existing derived table is computed without a DB step leaves the rows an older binary keeps writing computed the old way, inconsistent with the rest: such a change needs a step (breaking, or additive under this rule). |
| D40 | Asset identity and location (owner, 2026-11-19) | Asset records hold (1) an optional **full content hash** (BLAKE3), filled lazily and required before an asset leaves the machine (cloud upload, bundle export); (2) a **sampled fingerprint without mtime**; (3) a **location `(root, relative path)`**, where root is the project folder or a registered library id. Absolute host paths live only in server-local state, never in records. Cache keys and artifact ids derive from the content identity, not from mtime. Model v8 lands as planned; these changes, with `asset.update` reshaped to a relative location, ride U2 stage 1's bump (v9; sub-project 4 §4.9.6), which already re-blesses fixtures and opens old folders read-only (§6.2, §6.7). *Built (2026-11-24, arch-d40-schema9, #301, #302):* model v9, a breaking step of its own (U2 stage 1's tags shipped at 8). `Asset.location {root, path}`, root `project`, `library {id}`, `folder {id}` or `legacy`: a **linked folder** (owner, 2026-11-23) roots media outside the project and every library, registered server-locally when a file is linked; `legacy` is schema 8's path, upcast verbatim. `fingerprint` is `fp2:` (no mtime), `contentHash` an optional `blake3:`, filled by the new op `asset.hash`. Cache keys and artifact ids name the record's `fingerprint` string (§6.2, §6.7). *Built (2026-11-26, #639, owner decision 2026-11-26):* a merge that leaves the server's file facts out as already present (the target's own `asset.hash`/`asset.update` hold the same values) writes a `present` mark naming them, which counts as the merge, so the source derives merged; the mark is record and segment format 5, a breaking step (D39: older readers and followers stop with "update needed"; DB 14). The server writes no file facts on merged or archived branches; a branch stuck before recovers on its next merge (sub-project 4 §4.2, §4.1) |
| D41 | Same-branch writes (owner, 2026-11-19) | **Seen-rev plus footprints.** `fin` keeps planning each write at the current head (right for relative addresses). Every read returns the rev it was taken at; every write carries `seenRev`, its author's branch watermark (persisted in the record as an optional field); the server refuses the write when anything in its conflict footprint changed in `(min(seenRev, baseRev), head]`, and the conflict names the author of the record and what changed. Approval grants no longer hash the base rev or `seenRev`, so a retry that changes only `baseRev` or `seenRev` keeps the approval's identity and reuses a matching grant still held for that session and command (sub-project 7 §7.3). Plugin commands follow the same rule with the invoking agent's `seenRev`. No advisory claims (§6.3, §6.5, §9). *Design (2026-11-23, #303): built:* the store refuses a stale write whose rebase would change its ops and names each conflicting record's rev and author (`details.since`), the server keeps and stamps agents' and MCP clients' cursors, a person's `fin` keeps its own, and an approval covers its ops unmapped (#350) (sub-project 4 §4.3; sub-project 7 §5.5, §7.3, §11.2). *As built (2026-11-26, #688):* `fin look`, `listen`, `log` and `fonts ls` answer their rev and move the cursor too (a look or listen at the rev its job drew or measured, which may be past the head `fin` read; a queued one, one whose server names no such rev, one record and the font catalog move none). *Decided (owner, 2026-11-25, #703):* "every write" reads **"every write an author plans from a read"** (against a server that announces `tx.seenRev`: `tx.commit`, and a plugin command's commit, which always carries the invoking agent's `seenRev`). The server-planned kinds carry none and are not judged; they are a closed, kernel-only list: history records (undo, redo, merge, cherry-pick, revert), system authors (hash fill, relink) and job results (reprobe, the matte, authored as the caller). They keep the rebase treatment as a rule, not a gap: sub-project 4 §4.4's and §4.5's planners rebase them over every record since their frame, whoever wrote it, so they meet another author's unseen change under the rebase's rules (same edge, same parameter, removal), not the entity rule. The conflict footprint is what the write reads (sub-project 4 §4.3). "The rev its author last read" is a watermark per author and branch, **"the rev through which its author has seen every other author's record"**; sub-project 7 §11.2 says which reads move it (#688) (an agent's or MCP client's cursor is per author and branch; a person's file cursor is per project and branch, shared by every `$FIN_AUTHOR` on one server-data folder: one person under D44 and D53, decided #690; the author's own commits move it over their own records; sub-project 4 §4.3). A stored `seenRev` asserts the store judged the record. Rebasing the same submitted edit keeps it; a planner that builds a new record from one (undo, redo, rollback, merge, cherry-pick, revert) drops it. An own record that was not judged is compared as another author's when it lies above a compared record (an undo, redo or own copy) or is a copy (merge, cherry-pick) that is not her own, so it cannot pass a later judged write over an unseen change, and the cursor's own-records advance stops below it (#746; sub-project 4 §4.3). *Decided (design judge, 2026-11-25, #760):* her own copy (its author is the write's author and the record it re-ran is an `edit` of hers carrying `seenRev`: a merge's `origin`; a pick names only the origin root, whatever it picked, so a pick only when it can have re-run nothing but the root: no recovery, the root on its `from` branch, and no other record copying the root, else compared, the safe side; the store reads the origin) moves her frame as her undo does, when no compared record lies below it in the window; an origin that cannot be read, or is itself a copy, undo, redo or revert, makes the copy compared. Records judged by a build before this rule keep frame treatment (pre-release; bounded by the window and the cursor's advance). |
| D42 | Branch sharing (owner, 2026-11-19) | **Membership plus per-author review.** A branch has a set of writer sessions; a parent can add a child as a co-writer of its branch instead of forking. Review items, rollback, budgets and auto-merge gates are per author within a branch. A branch is archived only when no writer session is live. Forking a child branch stays the default for independent variants. `BRANCH_IN_USE` becomes a membership check (D14, D18, §6.5, §8.1) |
| D43 | Native subagents (owner, 2026-11-19) | Once D42 is built, provider-native subagents (the CLIs' own) are allowed: they run under the parent session's credential and budget and are attributed to the parent. Finisher sessions remain the way to get a separate author, budget, role and rollback. Supersedes "provider-native subagent features are disabled" (§8.1) |
| D44 | Undo scope (owner, 2026-11-19) | **Per person; agents separate.** A person's undo stack spans their devices. Records written before a subject (D53) existed are the owner's. Agent sessions keep their own stacks; a person undoes an agent's work through rollback, recorded as the person acting on that agent's transactions (§6.4). *Built (2026-11-24, arch-d40-schema9, #309):* one undo stack for the owner per branch, whatever device or `$FIN_AUTHOR` wrote the record, and one per non-person author; `Tx.stack` names a session's stack on a rollback's records, which carry the caller's author. Part of the breaking 8 → 9 step (§6.4; sub-project 4 §4.5) |
| D45 | Plugin SDK surface (owner, 2026-11-19) | The public plugin API is a **curated, named re-export** of `fin-core` types (no wildcard re-export), guarded by a gate that fails when the public set changes without a recorded host-API feature (D39) or major. The host **upcasts ops written by an older plugin**, so the promise of one host-API major back for 12 months holds for writes as well as reads. No second copy of the model (D8, §6.3, §7, §14.4) |
| D46 | Plugin wire (owner, 2026-11-19) | The plugin protocol gets **its own version**, separate from the internal worker job envelope (`fin-jobs`) it travels on. Files, model folders and runtimes reach a plugin as **named handles** the host resolves (plain local files underneath today), never as absolute host paths. D8's "JSON-RPC" is corrected to the NDJSON job envelope built in 8B (§14.1, §14.4) |
| D47 | Open vocabularies (owner, 2026-11-19) | Primitive ops stay kernel (D24 stands). These vocabularies open to plugin packs: **analysis artifact kinds** (publisher-qualified names, not a closed enum); **transitions** (kind name plus parameters, with a two-input shader ABI); **masks** (an item carries a list of masks: matte asset, shape, track matte); **generator items** (a new item kind whose pixels come from a pack shader). Masks, generators and transition kinds with parameters are persisted-format changes. As built: generator items and transition kinds with parameters rode U2 stage 1's breaking bump (model 9, D40); the mask list took its own additive step (model 12, D39; #314) (D12, §6.2, §12.6, §14.2) |
| D48 | Effect ABI and pinned presets (owner, 2026-11-19) | The only public effect ABI is the **stage ABI the built-in effects use** (multi-pass, with the pixel scale and input textures beyond the source today; its public form adds time, a seed and output larger than the layer, which no built-in has yet); the narrower `fn effect(uv, src)` form and "ABI 2" as separately specified are superseded by it. **Caption presets and safe zones are copied into the record when applied**, so a later release cannot move existing captions; a name may be kept as provenance only (§12.4, §14.2) |
| D49 | Proving the client contract (owner, 2026-11-19) | Before sub-project 9: 6F lands, then a **headless run of the real client path** (connect, open, subscribe, edit, preview frame) and a **skew test** with a client one schema version behind the server. Both are gates (§24). *Decided (owner, 2026-11-25, #720):* a newer client's tx is accepted at the server's version when the server meets the floor it sends (`minSchemaVersion`) and the tx decodes under the server's strict read; otherwise that edit alone is refused `EDIT_TOO_NEW` ("server update needed"), and a client a breaking step ahead is read-only. *Built (2026-11-26, #720):* every writer sends the floor only where it is read: the WASM client and `fin` to a server whose snapshot is behind them (`fin` reads the served version off the wire, and sends it with `fonts.plan` too, which reads the ops as the commit will), both plugin SDKs to a host announcing `wire:tx.minSchemaVersion` (a host built before it refuses the key), so a reader at the writer's version gets the bytes it always got. An edit restamped by the strict accept that decodes but is refused at apply for what depends on the server's parameter specs alone is `EDIT_TOO_NEW` naming the path: a path or effect kind with no spec in its scope (`PARAM_UNKNOWN`), an enum value not among the spec's (`PARAM_TYPE`), a value beyond a spec's bound (`INVALID_RANGE`), each marked `details.specOnly` where it is raised (`upgrade::SPEC_ONLY_CODES`); the same codes for the project's data (an item with no mask, no effect of that id) or a rule every model holds (a caption's `name` override, `enabled` as an effect param, a structural bound such as a positive frame rate) keep their code; a failure no op or key explains (a missing `txId`) stays `INVALID_OP`. **A step that adds parameters or effect kinds is additive only if every older parameter and effect kind keeps its meaning:** the older server applies the ones it knows as it reads them, and the upgrade tables' identity check does not cover the parameter registries, so a step that changes what an existing one means is breaking. *6F landed 2026-12-03* (#810 closed 029df502c; #813 T27 closed); Task 26, the Linux real desktop (#812), stays owed per the owner (2026-11-28). |
| D50 | Client contract additions (owner, 2026-11-19) | Added to the server contract now: `project.list` and **open/create by id** (reopens sub-project 5 owner decision 20, "no project lists"; folder paths remain a local-server convenience); a **`ClientContext`** on agent prompts (selection, playhead, visible range); a **patch-stream** subscribe mode that carries changed values, not only ids; **pending ops** (speculative apply and rebase in the WASM core); and an **ephemeral presence channel** (drag previews, which agent is working where, authored by the server from the session's commits and run state, and people's playhead and selection (owner, 2026-11-23)) (§6.6, §17) |
| D51 | Transcripts and errors (owner, 2026-11-19) | Stored tool calls take a **provider-neutral shape** (Finisher command name and arguments), with the provider's raw form kept alongside; kind lists tolerate new values. Error codes with **typed details** move into one generated catalogue in contracts, the single source for `fin`, the console and clients (§19) |
| D52 | Agents in the cloud (owner, 2026-11-19) | Claude Code and Codex are **local-only providers**. In the cloud the provider is the built-in loop behind a real **`ModelGateway` interface** (managed credits, metering), replacing the concrete class that hands out the pasted key. The built-in loop reaches parity where the cloud needs it, starting with image tool results so it can see rendered frames (D7, D28, §8.2) |
| D53 | Identity (owner, 2026-11-19) | The principal gains an optional **`subject`** (the person). UI and handlers **gate on scopes, not on principal kind**; kind checks go behind named predicates. Plugin data is keyed by plugin + project + subject, session or credential, **not by a hash of the caller's rights**. No roles or membership tables in the open core (§16, §17). *Built (2026-11-24, #309, #242):* the subject is the person the principal is, only the owner's (`"owner"`) exists, and only `local`, `console` and device principals carry it; kind checks go through named predicates under a gate; person checks outside the chain ask whether a person is present (sub-project 5 §4.4) |
| D54 | `fin` as a contract (owner, 2026-11-19) | The **command registry is the single source**: each command has a stable id, optional aliases with a deprecation window, and a declared output schema checked in tests; a gate fails on a rename without an alias. Built as part of 7G (D16, §4 rule 6, §9). *Amended (owner, 2026-11-23, #325; Q11, Q12):* a renamed command's old name stays a live alias until the next major release only, then it retires (only major releases count: at a major release cut every alias live in the latest release tag before the cut retires; a minor or patch cut changes no alias state); there is no rename gate until the first public release (Gitea #541). *Design (2026-11-25, #550):* a plugin command (`plugin:<id>/<command>`) declares its old names in its manifest (`contributes.commands[].aliases`, host feature `field:commands[].aliases`); the plugin host records every spelling it has seen, kept after uninstall, and rules, remembered allows and hooks resolve through them as through `fin`'s aliases; an install plan warns `commandsRemoved` (plugins §3.8, agent §7.2, §11.2). *Owner (2026-11-25, #727):* a live alias retires only in a higher major (0.x: minor), a retired one is never removed or revived, and a name never moves to another command; the registry's publish gate and the host's install and update plans enforce it (`PLUGIN_COMMAND_RENAMED`, `PLUGIN_COMMAND_REPOINTED`; the host is the boundary); bundled plugins carry no aliases before the first release (removed with `fin`'s check under #541); a plugin command runs by a live alias with the host's `deprecated` notice and answers `COMMAND_RETIRED` by a retired one, as `fin` does. *Owner (2026-11-25, #747):* a removed command stops its running names too, so the publish gate allows a removal only where a retire is (a higher major, 0.x: minor; `removedEarly`), and a publisher declares one (`fin-plugin registry publish --removes`) instead of it reading as a rename without an alias; this binds only future publishes, so hosts refuse no update for it (plugins §3.8 item 6). *As built (2026-11-25, #230, Task 6):* one feature module per command group (`crates/fin/src/registry/<group>.rs`) holds each command's whole row: its `ord` (registry order, steps of 10), its `Mark`s (path arguments, flag exceptions, D41's `Sees`), its RPC row, its parse sample and its round-trip examples; the emitter (`scripts/registries/fin-commands.mjs`) indexes the modules and mirrors `CLI_COMMANDS` and `CLI_FLAGS` into `fin-core` from `registry.json` and `fin-flags.json`; output types stay in the shared `*_out.rs` files (Gitea #765) (§9 item 12). *Owner (2026-11-25, #771): the second sanctioned pre-release breaking pass over the declared outputs* (D39): the media results' clashing keys renamed, old → new in D39's row and §9 item 12; no rename gate applies before the first release (#541). Plan: `docs/superpowers/plans/2026-11-23-arch-fin-commands.md` (7G Batch F) |
| D55 | Storage seam (owner, 2026-11-19) | `fin-store` gains a **`SegmentStore`** (project-folder I/O) and a **`LeaseAuthority`** trait, with the local filesystem as the only implementation, introduced during U2 stages 2–3. No behaviour change (D38, §6.7, §7). *Built (#326):* both traits; the one behaviour change is that an acquisition's epoch floor that cannot be read in full refuses the claim (§6.7). A test-only in-memory folder and authority bind both seams with no trait change |

---

## 3. Naming

| Thing | Name |
|---|---|
| Product | Finisher |
| Server | `finisherd` |
| Agent CLI | `fin` |
| Rust crates | `fin-*` |
| TS packages | `@finisher/*` |
| Project-internal dir | `.finisher/` |
| Cloud repo (private) | `finisher-cloud` |
| Copyleft plugins repo | `finisher-plugins-copyleft` |

---

## 4. System topology

```
 Clients ───────────────────────────────────────────────────────────────────────
  Electron desktop      Web browser        Mobile (later)      fin CLI      MCP adapter
        │                    │                  │                  │            │
        └──── one versioned protocol: Effect RPC over WebSocket + HTTP ────────┘
              (snapshot + sequenced op streams; local socket for fin)
                                     │
 finisherd (Node, TypeScript, Effect 4) ─────────────────────────────────────────
  gateway · auth/pairing · environments · agent runtime · jobs · plugin host ·
  hooks · review · broadcast · library indexer · app store (SQLite, non-edit state)
                                     │ napi-rs (async, off the event loop)
 Rust ───────────────────────────────────────────────────────────────────────────
  fin-node  → fin-core (model, ops, eval, layout, branch, schema) + fin-store
  workers   → fin-codecs, fin-compositor, fin-audio, fin-captions, thorvg, resvg, ONNX
  fin-wasm  → fin-core + fin-compositor + fin-audio for client preview
  fin       → static CLI binary, links fin-core, talks to finisherd over local socket
```

**Rules**
1. Every edit enters through one gateway as an operation. Nothing else writes canonical state.
2. The server is identical everywhere: embedded in desktop, headless on any OS or a NAS, and composed into the private cloud.
3. Crash-prone native work runs out of process, with a hard kill on timeout or cancel.
4. One protocol definition: RPC envelopes in Effect Schema; model, op and diff types are owned by `fin-core`; the error catalogue (codes, classes and the details types of everything outside the kernel) by `fin-errors`, which depends on `fin-core` and never the reverse; both are exported as JSON Schema, from which TypeScript types are generated. *(Amended 2026-11-23, #323: the error types were `fin-core`'s; `fin-errors` builds for WASM and is not part of the plugin SDK's public set.)*
5. **The stable contract is the versioned JSON op format plus its JSON Schema**, not a crate or package.
   - **Decided (owner, 2026-11-19; D39):** each step of that format, and of the protocol, is additive (older readers tolerate and preserve unknown ops, fields, union and enum members) or breaking (refused with an "update needed" error naming both versions). Every reader tolerates unknown union and enum members on streams, and the client protocol is a min/max range the client states in its hello. Built for the protocol (2026-11-19, #299; sub-project 5 §3.6): the hello and the WebSocket carry the client's range and the stream readers in this repository skip unknown members. *Built (2026-11-24, arch-d40-schema9, #298):* for the model format: each step's class is in the upgrade tables and each value carries its floor; a value whose floor is above the reader is `NEWER_FORMAT {class: "breaking"}`, one whose floor the reader meets is read in part and its branch is read-only `NEWER_FORMAT {class: "additive", sinceSeq}` (§6.6; sub-project 4 §3.2).
   - *As built (2026-11-24, #323 Task 3):* error codes are read the same way: an error's `code` is an open string, a code the reader does not know is `internal`, and a typed details struct ignores fields it does not know (§19).
6. Command-pattern permissions (§8.3) and `PreCommand` hooks (§10) apply to the **command registry**, whatever the transport: `fin`, MCP, plugin, UI composer.
   - **Decided (owner, 2026-11-19; D54):** the registry is the single source of the command contract: a stable id per command, aliases with a deprecation window, a declared output schema checked in tests, and a gate that fails on a rename without an alias. 7G builds it.
   - **Design (2026-11-23, #325), as built (ids and aliases):** permissions and hooks apply to the current command whatever spelling named it: `fin` resolves a command alias before anything reads the command line (`crates/fin/src/registry_alias.rs`, agent spec §11.2); the server's resolution of old names in rules, remembered approvals, roles and hooks is the D54 plan's Task 2, not built yet.

---

## 5. Open core and private cloud

**Cells (owner decision 2026-11-19, D38).** The hosted cloud runs one `finisherd` per org, each project keeps its own SQLite, and the open core has no tenant dimension. To run a cell the cloud binds the seams below (D21's "additive only"); the product-level extension points listed after the table are unchanged.

| Seam (open) | Local default | Cloud cell (private) | In code today |
|---|---|---|---|
| Segment store (`SegmentStore`, project-folder I/O) | The project folder on local disk, NAS or a synced folder (§6.7) | Object storage | Built (#326): `fin_store::folder::SegmentStore`; `LocalFolder` is the only implementation; `Store` holds `Arc<dyn SegmentStore>` (`OpenOptions::backends`), and a test-only in-memory folder passes the same suite (D55) |
| Lease authority (`LeaseAuthority`) | The lease files in the project folder (§6.7) | The cloud's lease service | Built (#326): `fin_store::lease::authority::{LeaseAuthority, LeaseContender, HeldLease, LeaseFence}`; `FolderLeaseAuthority` (lease v3 on the lease's files) is the only implementation; the store takes its lease from the authority it is given (`OpenOptions::backends`), holds it as a sole owner (`Box<dyn HeldLease>`) and hands its I/O a `LeaseFence`; the closed enums `StoreLease` and `Fence` are gone. A test-only in-memory authority, checked by its own seam tests (it models no storage kinds or confirmation rules, claim files or self-fencing): with the in-memory folder, two stores share a project that has no file on disk, and the lease passes between them (plan Task 8, D55) |
| Media blob store | Local disk, NAS, synced folders; media bytes over capability URLs | S3-compatible storage, signed URLs | Not built: library files are read through `fin-library`, whose `Source` trait abstracts listing a root only |
| Job-input materialiser (worker placement) | Local workers reading local files | Remote GPU workers that fetch their inputs | Built (#327): `JobInputMaterialiser` in `finisherd` (`materialise`, `collect`, `release`), bound per worker family; the local materialiser (`localJobInputMaterialiser`) binds local files; media manifests name inputs, not paths (until #327 they carried absolute paths, `fin_media::jobs::OriginalFile`), and only the binding written where the worker runs holds host paths (control-plane spec §6.4). Placement is still local only: `fin-jobhost`'s `Spawner` hook places processes under the sandbox on this host |
| `ModelGateway` | User keys, agent CLIs (bundled Codex, user-installed Claude Code) | The built-in loop on managed credits, with metering (D52) | Built (#324): the `ModelGateway` interface in `finisherd` (`status`, `client`, `forget`); `LocalModelGateway` behind it opens the pasted key per attempt (agent spec §10) |
| Identity (subject and scopes) | Device pairing, single owner | Accounts, OAuth/SSO, orgs | Built (#309): the owner's subject: `local`, `console` and device principals carry `subject: "owner"` (D53, §16). Not built: a seam that mints any other subject, and everything that waits for one (records, audit rows, devices and plugin data per subject) |

- *Superseded (owner decision 2026-11-19, D38):* the earlier rows, replaced by the table above: `AuthProvider`/`Identity` (local: device pairing, single owner; cloud: accounts, OAuth/SSO, orgs, roles), `ProjectStoreBackend` (local: SQLite in local server data plus project segment export; cloud: "Postgres + object storage, multi-tenant", replaced by cells), `MediaStorage` (local: local disk, NAS, synced folders; cloud: S3-compatible, signed URLs, proxy streaming) and `WorkerPool` (local workers; cloud: a remote GPU fleet). None of them exists as an interface in code.
- **Unchanged by D38, and not built:** `Metering`/`Entitlements` (local: no-op; cloud: billing, plan limits), `ShareService` (local: exported HTML review folder; cloud: hosted review links, team workspaces), `ConnectRelay` (local: none, LAN/Tailscale/SSH routes; cloud: account-linked relay and managed tunnels) and the frontend extension slots (local: empty; cloud: billing, team, account and share UI). None exists as an interface in code; `connect` is a reserved route kind (contracts `devices.ts`). Design: their interfaces, in the `finisher-cloud` design.
- Clients discover cloud features as handshake capabilities.
- **The open-repo CI guard fails on imports of cloud-only packages** (an import-graph check, not name matching).
- The cloud repo runs the open repo's test suites against its implementations.

---

## 6. Data model, op log, branches, sync, storage

### 6.1 Project layout

```
MyProject/                      (may live on local disk, NAS, or a cloud-synced folder)
  finisher.project.json         project id, name, schema version, library refs
  .finisher/
    segments/                   immutable op-log segments + snapshots (sync-safe, §6.7)
    lease.json                  writer lease (server id, heartbeat)
  sources/                      optional managed copies of media
  workspace/shared/, workspace/<session-id>/    agent/user scratch (agents read+write)
  assets/                       registered assets (server-written, write-once files)
```

- The **live working database** is on the server's local disk at `<server-data>/projects/<project-id>/project.fdb`, never in the project folder (§6.7).
- Caches, proxies and analysis artifacts are content-addressed in `<server-data>/cache/`. They are regenerable and never synced.

### 6.2 Model

- `Project` → `Timeline`s, `Bin`s, `Asset`s.
- `Timeline` → `Track`s → `Item`s: clip, gap, caption block, Lottie graphic, SVG/image, adjustment layer.
- Items carry typed `Effect`s, a `mask` (§12.6), audio params (§12.7) and `Keyframe` lanes.
- Time is rational.
- **Analysis artifacts** attach to assets and are referenced by ops but are not timeline state: transcripts, alignments, scenes, embeddings, face tracks, loudness, beats. **Mattes are project assets** in `assets/` (owner decision of 2026-11-07, sub-project 8 decision 3; project schema version 7), not regenerable cache, because a matte producer's output may not be reproducible.
- **Decided (owner, 2026-11-19; D40):** an asset record holds an optional full BLAKE3 content hash (required before the asset leaves the machine), a sampled fingerprint without mtime, and its location as `(root, relative path)`, root being the project folder or a registered library id; absolute host paths live only in server-local state. *Built (2026-11-24, arch-d40-schema9, #301):* in model v9 (sub-project 4 §5.7): `Asset {id, kind, location, fingerprint, contentHash?, …}` with `location {root, path}`, root `project`, `library {id}`, `folder {id}` (a linked folder: owner decision, 2026-11-23, for a file outside the project and every library) or `legacy` (schema 8's path, from replay only); `path` is gone. The path is relative, in a grammar any server can hold (Windows' included), and ids are lower-case ULIDs. `fingerprint` is `fp2:` (size and samples, no mtime); `contentHash` is `blake3:`, filled at probe up to 256 MiB and by a background job above, committed as `asset.hash`. The same breaking step carries D41's and D44's record fields (`Tx.seenRev`, `Tx.stack`, a reserved `Tx.subject`) and D47's generator item and transition kinds; a value labelled 8 holding a member new in 9 is `INVALID_FORMAT`.
- **Decided (owner, 2026-11-19; D47):** an item carries a list of masks (matte asset, shape, track matte); transitions are a kind name plus parameters; a generator item is an item kind whose pixels come from a pack shader; analysis artifact kinds are publisher-qualified names, not a closed enum. As built, generators rode U2 stage 1's bump and masks took their own additive step (D39). *Built (2026-11-24, arch-d40-schema9, #314):* the generator item kind and transition kind names with `params` are in model v9's breaking step (sub-project 4 §4.9.6, §5.1), since an older reader skipping their ops would get known items wrong; creating either from a client is refused `notYet` until 8H. *Built (2026-11-26, arch-314-mask-list, #314):* the mask list is model 12, an additive step (floor stays 11): `Common.masks` of entries `mk<n>` (a matte asset, a rect or ellipse shape, or a track matte; a source kind a reader does not know is kept verbatim) beside the legacy `mask`, the ops `mask.add|update|move|drop`, `masks.<mk>.<param>` paths and per-instance track-matte plans (§12.6); the compositors draw it with the vocabularies plan's Task 7, which lands with it. Design: the mask list, transition and generator records and the two-input shader ABI, in the U2 stage 1 and first-class plugins plans.

### 6.3 Operations

- Each op is typed and versioned.
- Envelope: `opId`, `author`, `branch`, `baseRev`, `txId`, `schemaVersion`.
  - **Decided (owner, 2026-11-19; D41):** a record also persists the optional `seenRev`, its author's branch watermark (§6.5). *Design (2026-11-23, #303): built:* model v9's `Tx.seenRev`, stored as stamped and omitted when absent (sub-project 4 §3.2, §4.3).
- Pipeline: validate → apply → append → broadcast. Transactions are atomic.
- Every op defines `invert` and rebase hooks.
- **Primitive ops are defined only in `fin-core`.**
- **Plugin commands are expanded on the server, against a pinned snapshot:**
  1. The host gives the plugin a read snapshot at `rev`.
  2. The plugin returns one transaction tagged with that `baseRev`.
  3. `fin-core` validates it and rebases it, or rejects it with `Conflict`.
  - **Decided (owner, 2026-11-19; D41, D45):** the transaction carries the invoking agent's `seenRev` and follows §6.5's footprint rule; the host upcasts ops written by an older plugin before validating them, so the one-major-back promise covers writes. Built for `seenRev` on the server side (2026-11-23, #303; plugins-first-class §3.2): the host pins the invoker's read cursor at invoke and the chain stamps the commit from it; the store judges it (#634; sub-project 4 §4.3). Built for the upcast (D45): a plugin transaction stamped with an older model schema is brought up by the client-op upcasters before it is checked (`crates/fin-node/src/plugin_outcome.rs`, #311). The plugins spec's §24.4 is the one validation record for the plugin host.

### 6.4 Branches and undo

- **Branches:**
  - `main` is the default view.
  - Agent drafts, critic fixes and variants are branches.
  - **Merge** rebases the branch's transactions onto `main` with re-validation. Conflicts become review items.
  - Cherry-pick works per transaction.
  - `checkpoint` names a revision; `try` makes a throwaway sub-branch.
  - *As built (5E):* conflicts become `mergeConflict` review items, a rejection is a durable `drop` record, and a merge can be limited to what was reviewed: control-plane spec §8 (item 25 of §27).
- **Undo appends; the log is never truncated.**
  - Undoing transaction *T* = append the inverse of *T*, rebased onto the current head. If it can't be rebased, the result is a typed `Conflict`.
  - Undo/redo stacks are kept per (author, branch).
    - *Superseded (owner decision 2026-11-19, D44):* a person's stack spans their devices, and records written before a subject existed (D53) are the owner's. Agent sessions keep their own stacks; a person undoes an agent's work through rollback, recorded as the person acting on that agent's transactions. Until it is built, the stack per (author, branch) above is what is built. Design: the stack's key across devices and branches, with D53's `subject`.
      - *Design (2026-11-23, #309), built:* stacks stay per branch, keyed by `fin_core::history::stack_key` of the author: `agent:`, `mcp:`, `plugin:`, `policy:` and `system:` authors each have their own; every other author (`fin`, any `$FIN_AUTHOR`, `device:<id>`, legacy authors) is the owner's. No record names the owner. A rollback's undo and redo records carry the caller's author (the person's, or a parent session's) and `Tx.stack`, the session's; a person's principal may not send a reserved author. Rides the breaking 8 → 9 step (sub-project 4 §4.5; agent spec §5.3).
  - Stacks are **dropped when the branch is merged**. After a merge, reverting means a new revert transaction on the target branch.
  - `fin undo --to <checkpoint>` = append the inverses of all of that author's later transactions on that branch, newest first.
  - Property tests cover undo with interleaved authors, after rebase and after cherry-pick (§22).

### 6.5 Concurrency

- Every write carries `baseRev`. The server auto-rebases when that is safe, otherwise returns `Conflict`.
  - *Superseded (owner decision 2026-11-19, D41):* `fin` keeps planning each write at the current head; every read returns the rev it was taken at, every write carries `seenRev` (its author's branch watermark), and the server refuses a write when anything in its conflict footprint changed in `(min(seenRev, baseRev), head]`, with a conflict that names the author of the record and what changed. Approval grants stop hashing the base rev and `seenRev`, so a retry that changes only `baseRev` or `seenRev` keeps the approval's identity and reuses a matching grant still held for that session and command (sub-project 7 §7.3). No advisory claims. *Design (2026-11-23, #303): built:* `Store::commit` judges a write that carries `seenRev` over `(min(seenRev, baseRev), head]` against the compared records (another author's, and some of the writer's own) and refuses it when its rebase would change its ops, and a write without one is rebased by the rule above (sub-project 4 §4.3).
  - *Superseded (owner decision 2026-11-19, D42):* a branch has a set of writer sessions, and a parent can add a child as a co-writer instead of forking; review items, rollback, budgets and auto-merge gates are per author within the branch, and a branch is archived only when no writer session is live. `BRANCH_IN_USE` becomes a membership check. Until it is built, one session writes a branch.
- **One writer per project:** exactly one `finisherd` holds a project's writer lease (§6.7). All writers go through it.
  - *Superseded (owner decision 2026-11-16, D1); Batch U part 2 builds it:* leases and logs become **per branch**, and each device gets its own id namespace, so a device that is offline (a phone, sub-project 12) can write its own branch and merge it on reconnect. Until Batch U part 2 lands, the per-project lease above is what is built. The format was decided on 2026-11-18 and is sub-project 4 §4.9, built in three stages: device-tagged ids, per-branch logs, and per-branch leases with one beat per server. Across folders (a phone's sync RPC), only a branch's creating device appends to it (§4.9.4). Sub-project 4 §2 principle 4, §3.3, §3.5 and §4.1 carry the same mark.
  - *Built (U2 stage 3, #216, 2026-11-27):* the per-branch leases (sub-project 4 §4.9.3). A server acquires a branch's lease on demand at its first write (open takes only the restart shortcut's re-takes and branches with rows to export), and releases it after the branch has been idle for 6 beats (30 s; 10 min on a sync folder); a live writer session's binding keeps its branch's lease. Liveness rides on one beat file per server (`.finisher/leases/<deviceHash>.beat`), written by one scheduler thread per open project, never one per lease, which also runs one shared fence pass for every lease it holds. Two servers write different branches of one folder at once; a branch held elsewhere is read-only `LEASE_HELD` `{branch, holder}` for this server alone. On one server, writes to different branches no longer wait for each other outside the database: finisherd locks per branch, and a write's lease acquisition, catch-up pass and fence run without the store, then one transaction (sub-project 4 §4.9.7 check 1: the read pool, id allocator and re-planning were not built: below the (a″) gate on local disk; a network share is not yet measured). A relay lease records `relayFor`, the remote appender's device hash (sub-project 4 §4.9.4); only sub-project 12's push will acquire one. The wire: `project.status` has `leases`, `beat` and `relays` in place of `lease`, and `project.takeover` (`fin project takeover`) takes a branch (default `main`).
- Other servers can open the project read-only.

### 6.6 Live sync

- Clients subscribe to `(project, branch)` and receive a snapshot at sequence *N*, then **committed ops** with sequence > *N*.
- Clients replay those ops through `fin-wasm`. Diffs from `fin-node.apply` serve only TS-side consumers (review, hooks, notifications).
- Binary data moves on separate channels, referenced by hash.
- Snapshots and ops are versioned; migrations are tested functions.
  - *Owner decision 2026-11-16 (D5):* migrations (upcasters) only rewrite shapes. A change in an op's meaning is a new op or mode, never a reinterpretation of an existing op's records (sub-project 4 §3.2).
  - **Decided (owner, 2026-11-19; D39):** each step is additive or breaking (§4 rule 5). Clients, `fin`, the plugin SDK and mobile tolerate unknown ops, fields and union and enum members on these streams, preserving them where they do not need them; a breaking step is refused with "update needed", never reported as damaged history. Additive steps get no version-only DB migration that only locks out older binaries. *Built (2026-11-24, arch-d40-schema9, #298; sub-project 4 §3.1, §3.2):* model steps and DB migrations each have a class, and `migrations::check` refuses `DB_TOO_NEW` only on `minReaderVersion`. A value one step up whose floor the reader meets is read tolerantly: ops that do not decode or apply are skipped, unknown keys ignored, and the branch is read-only `NEWER_FORMAT {class: "additive", sinceSeq}` from that seq while reads, follow, `tx.get`, history and the streams keep serving the stored JSON. No state-derived output (snapshot row, `.fsnap`, pack snapshot) comes from a partial state, so stored bytes keep what the reader did not know. Every step so far is breaking (`MIN_READER_SCHEMA` 9); the WASM client reads tolerantly too (#317, f17f387d6), and the first additive DB step with a derived table needs the D39 rule for an older binary's writes first (#637).
- **Decided (owner, 2026-11-19; D50):** a subscription can also take a **patch-stream** mode that carries changed values, not only ids; the WASM core applies **pending ops** speculatively and rebases them on committed ones; an **ephemeral presence channel**, never in the log, carries drag previews and which agent is working where. Built: the patch stream, as its own stream RPC `patches.subscribe` of entity-level patches (2026-11-19, #320; sub-project 5 §9). Not built: the client's queue that sends pending ops. Design (2026-11-23, #321): `presence.subscribe` and `presence.update` on the RPC connection, per project; drags, agents, and people's playhead and selection (owner, 2026-11-23; visible to readers of the sender's branch, read-only viewers publish them, owner 2026-11-24); a drag needs write on its branch, a view state is a read; one latest state per connection, 30 updates and 20 sends a second, 10 s TTL, 64 senders, 16 KiB; never stored; not across servers (sub-project 5 §9). Built: its contract, hub and RPCs (2026-11-24), agents' presence (authored by the server) and the client's (2026-11-27, `@finisher/preview` `session/presence.ts`): the local drag, playhead and selection published (20 a second, a clear at once); others' drags on the client's branch drawn as transient overlays under the frame rule (same generation, `at.rev` reached), in the order each drag began, at most 7 so the local drag always fits (Fable ruling, 2026-11-27); playheads, selections, agents' focus and other branches listed, never drawn; the client-path run's `presence` step (D49). Design (2026-11-23, #321): the core holds the committed state and a queue of client transactions; frames show both; a pending entity is named by `(txId, placeholder)`, and a pending effect inside a parameter path by `(txId, placeholder, param)` (owner, 2026-11-24, #572); a time-form keyframe op is bound once, over the committed state plus the author's earlier pending edits, and is a key-form op after that (owner, 2026-11-24, #623; sub-project 4 §5.12.3); an own record replaces its prediction; the sent transaction is predicted with the server's `rebase_tx_env`, the queue as one transaction (the ops concatenated) rebased over the records since; one is sent at a time; a refusal drops it and what depended on it; `seenRev` is the proposing rev; at most 64 pending; none on the patch stream. Built: that queue, its speculative apply and its rebase (`fin-wasm` `core/pending*.rs`, `2026-11-23-arch-client-additions.md` Tasks 3–4). Built too (#599): a session the embedder stamps with the author the server will stamp sends each transaction's proposing rev as `seenRev` for its whole life, with `seenGeneration`, and runs the store's seen-rev judgment (`judge_rewinding`) as if each queued transaction were sent at the head after the ones before it, so one the server would refuse is dropped before it is sent (checked against the store as the server, `pending_props.rs` `judges_as_the_store`); an unstamped session sends neither; nothing is judged while a sent transaction is in flight (the judgment would count it committed; the queue is judged once it resolves or is refused); a window longer than `SEEN_WINDOW_MAX` is `SEEN_TOO_OLD` whoever wrote its records, as in the store; a held queue and a transaction whose window the client no longer holds are left to the server; a verdict is the head's: a later record can change it. The presence channel's agents and client: built by `2026-11-23-arch-client-additions.md` Tasks 8–9. The drawn queue matches the store's commit only up to the first propose after a send (#321 follow-up).

### 6.7 Storage locations: local, NAS, cloud-synced (first-class)

**Rule:** SQLite and OS file locks are never used on network or synced storage. Everything written to such storage is written once and immutable, by temp-file-then-rename, so SMB/NFS and Dropbox/iCloud/Google Drive/OneDrive sync handle it correctly.

**Media libraries**
- A **library** is a registered root on local disk, NAS (SMB/NFS mount or UNC path) or a synced folder. Libraries are read-only to Finisher by default.
- **Change detection:** native file-system events on local disks; on network and synced roots, periodic scans with configurable cadence (FS events are unreliable on SMB/NFS).
- **Identity without reading terabytes:** a fast fingerprint (size + mtime + sampled head/middle/tail hash), upgraded to a full hash lazily when an asset is used in a project.
  - *Superseded (owner decision 2026-11-19, D40); U2 stage 1 builds it:* the sampled fingerprint drops mtime; the full hash is BLAKE3, filled lazily and required before an asset leaves the machine (cloud upload, bundle export); cache keys and artifact ids derive from the content identity, not from mtime. Until then the fingerprint above is what is built. *Built (2026-11-24, arch-d40-schema9, #301, #302):* `fp2:` is BLAKE3 over the size and `fp1`'s three 64 KiB samples, without mtime, so a touched file and a copy on another machine keep it; mtime stays a server-local change hint. The library catalog holds `fp2` (sub-project 5 §7.1, §7.3). The full hash is filled at probe up to 256 MiB and by a background job above, and `ASSET_HASH_MISSING` is the gate bundle export and cloud upload will call. Cache keys and artifact ids name the asset record's `fingerprint` string; entries keyed by `fp1` are not migrated and age out by eviction (sub-project 6 §7.2).
- **Background indexing jobs** (throttled, resumable, pausable, bandwidth-aware): probe, then proxy, then transcription and alignment, then scenes, then embeddings.
  - Results live in the server's local cache, keyed by fingerprint.
  - *Built (2026-11-28, sub-project 6E Batch I, Task 29; sub-project 6 §32):* a refresh of a changed original (an `asset.update` naming the asset's own location, OD2a) moves the asset to a new cache key: the new fingerprint's proxy and, on an audio track, its PCM feed are queued in the background as for a new asset, while every media cache entry of the old fingerprint (proxies, thumbnails, waveforms, PCM feeds) and every analysis artifact made from it stay pinned `refresh:<branch>:<key>` so an undo finds its caches. The pins are per branch and derived from the branch's log after each record that updates, removes or adds the asset (only the records naming it, `Store::log_of_asset`): they go once the refresh is no longer in effect there (undone, reverted, its merge undone) or its asset is removed (a redo pins again); fin-store keeps no undo horizon, so otherwise they last the server run, as every cache pin does.
  - The whole library becomes searchable by agents (`fin search`, `fin library …`).
- **Proxies are always cached locally**, so editing and preview never stream originals over the network. Final export reads originals.
- **Offline libraries:** when a NAS is unreachable, the cached proxies and analysis keep working for editing and preview. Export waits and reports exactly which originals are missing.
- **Remote media:** a remote `finisherd` (for example one on the NAS) reads libraries it can mount. Client-local files reach a remote server through **remote ingest**: chunked, resumable upload into `sources/` of a server-side project.

**Server data is local (as built, review #4):** the server-data root and every project's data folder (`<server-data>/projects/<id>/`, the `project.fdb` with its WAL and OS locks) must be on a known local filesystem, judged where the path really lands (symlinks and ancestors resolved; the nearest existing ancestor for a path not made yet). Known local: Linux ext2/3/4, XFS, Btrfs, ZFS, F2FS, bcachefs, tmpfs, ramfs; macOS APFS, HFS+; Windows NTFS, ReFS on a fixed drive; and in each case not a sync client's folder. Anything else is `SERVER_DATA_NOT_LOCAL` (details `path`, `resolved`, `filesystem`, `override`), including a container's overlayfs, which hides the disk under it: a Docker `finisherd` keeps its server data on a mounted volume. `FIN_ALLOW_NONLOCAL_SERVER_DATA=1` accepts any filesystem at the person's risk. `finisherd` checks the root at every start before it creates anything (fin-node `checkServerDataLocal`); `Store::create` and `Store::open` check the project's data folder before writing (`fin_store::locality`; `OpenOptions::allow_nonlocal` for tests). The restart shortcut's own local-disk test (which accepts overlayfs: OS locks work there between processes of one host) is unchanged.

**Projects in synced or network folders**
- The working `project.fdb` stays on the server's local disk.
- The project folder receives a **sync-safe export**:
  - immutable op-log **segment files** `.finisher/segments/<serverId>-<seq>.seg`, appended every few seconds and at transaction boundaries;
  - periodic **snapshot files**;
  - `finisher.project.json`.
- **Opening a project:** the server compares segments in the folder with its local database. It imports any segments it lacks (for example ones written by another machine) and rebuilds or catches up the database. A project folder can therefore move between machines or servers by syncing alone.
- **Single writer without OS locks:** `.finisher/lease.json` holds the server ID and a heartbeat, refreshed every 15 s.
  - Another server that finds a fresh lease opens **read-only** and offers "take over", which requires the lease to be stale or the user to confirm.
  - Sync conflict copies of the lease or segments are detected (unknown server ID, duplicate seq). The project goes read-only with a clear recovery prompt; it is never silently merged.
  - *Superseded in part (owner decision 2026-11-16, D1); Batch U part 2 builds it:* the lease and the log become per branch (§6.5), so §6.1's single `lease.json` and the per-project segment line change; the file layout is sub-project 4 §4.9 (decided 2026-11-18): `.finisher/leases/<branch>.json` and its claims per branch, one `<serverId>.beat` per server, and `.finisher/devices/` for id namespaces. *Built (U2 stage 3, #216):* the per-branch leases; new folders have no `lease.json`. Every server id in the lease files is the per-project device hash (`leases/<deviceHash>.beat`, `lease.probe-<deviceHash>`), and the beat is rewritten every 5 s (60 s on a sync folder), not 15 s. A fresh lease held elsewhere makes that branch read-only, not the project, and "take over" names the branch (§6.5). The OS lock of the restart shortcut, `beat.lock`, is in server data on local disk, never in the folder. **The recorded storage kind is sticky** (built 2026-11-17, sub-project 4 §3.5): a project file that recorded a sync folder stays a sync folder, and each machine's `resolve` takes the stronger of detected and recorded. **Mobile targets** (iOS, Android, and any target without a probe) default to `sync:unknown`, never local (built 2026-11-17).
- `assets/` and `workspace/` work normally on network and synced storage: write-once files, temp-then-rename. `workspace/` scanning uses polling on network roots.
- **Decided (owner, 2026-11-19; D55, D38):** `fin-store`'s project-folder I/O and lease go behind a `SegmentStore` and a `LeaseAuthority` trait, with the local filesystem as the only implementation, during U2 stages 2–3; no behaviour change. These are two of the cloud's seams (§5). *Design (2026-11-23, #326; plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`):* `SegmentStore` covers Finisher's own files in the folder (the project file, `.finisher/{segments,snapshots,compaction,devices}`), `LeaseAuthority` the lease's files; server data, the storage-kind probe and asset placement stay outside both. `SegmentStore` is stage 2's first batch, `LeaseAuthority` stage 3's. *Built (#326):* `SegmentStore` is the store's only way to the folder; `LeaseAuthority` is the store's only way to its lease (Tasks 6–7 of the plan): a store given a folder that is not a directory on this machine needs an authority too, and the creator's retry waits by observing the authority. An acquisition's epoch floor that cannot be read in full (a segment listing cut short or failing) refuses the claim with a transient `Lost` instead of claiming above a floor that may be too low. Proof that something other than a filesystem binds them (plan Task 8): a test-only in-memory folder and authority carry a project with no file on disk, shared by two stores.

**Server on the NAS**
- `finisherd` runs headless in Docker on a Linux NAS (Synology, TrueNAS, Unraid) or any server, with the NAS libraries mounted locally.
- Agents and jobs run next to the media.
- Hardware acceleration comes from the NAS GPU if one exists; otherwise jobs can be routed to a paired workstation's worker pool (later; `WorkerPool`, which D38 replaces with the job-input materialiser seam, §5, built as `JobInputMaterialiser` in #327; whether the open core ships a second, remote materialiser is decided when sub-project 9 is planned).

### 6.8 Op-log maintenance, backup, recovery

- **Snapshots** every N ops or minutes per branch.
- **Branch archiving:** rejected or abandoned branches are squashed to a summary and archived after a configurable period. History on `main` is kept.
- **Compaction** folds old segments into a snapshot plus a tail. Exported segments are compacted the same way, with old segment files removed only after the new snapshot is synced (two-phase).
- **Backups:** `VACUUM INTO` local backups on a schedule, plus the segment export, which is itself an off-machine backup when the folder is on a NAS or synced.
- **Integrity:** checksums on segments; database integrity check on open; automatic rebuild from segments if the local database is damaged.
- The atomic-save, journal and recovery ideas from the legacy app are ported explicitly (§25).

---

## 7. Rust / TypeScript boundary

| Crate | Responsibility |
|---|---|
| `fin-core` | Pure, no I/O, WASM-compatible. `model/`, `ops/` (one module per op: schema, validate, apply, invert, rebase), `eval/` (rational time, keyframes, easing, params, nesting, audio params), `layout/` (caption measurement; fonts injected), `branch/` (rebase, undo, conflicts), `schema/` (JSON Schema export) |
| `fin-store` | rusqlite op log on local disk, snapshots, segment export/import, lease, compaction; project-folder I/O and the lease behind the `SegmentStore` and `LeaseAuthority` traits from U2 stages 2–3 (D55; both built, #326) |
| `fin-node` | napi-rs: `open`, `apply(baseRev, tx) → diff \| error`, `rebase`, `undo`, `view(budget)`, `snapshot`, `importSegments`. Async on a thread pool. |
| `fin-wasm` | `fin-core` + `fin-compositor` + `fin-audio` for clients (no store) |
| `fin-compositor` | wgpu video render graph (native + WASM) |
| `fin-audio` | Audio mixer (native + WASM), §12.7 |
| `fin-codecs` | OS/hardware codecs + process-based backend trait |
| `fin-captions` | Caption rasterisation |
| `fin-jobs` | The job envelope (NDJSON protocol types, Rust → JSON Schema → generated TS) and the worker and helper runtimes every family links, with host calls and the self-sandbox entry; creates no process (sub-project 5C-1) |
| `fin-jobhost` | The host side of the job system (an rlib linked into `fin-node` as its `jobhost` module): spawning behind the `Spawner` hook, host-owned kill domains on every OS, framing, timers, memory limits, the Unix watchdog client (sub-project 5C-1) |
| `fin-workers` | The one worker binary, `fin-workers <family> [--warm]`, found beside the `fin-node` `.node` file; 5C-1 ships the `test` family (behind `test-hooks`), the Unix `watchdog` and the Windows `--spawn-broker`; sub-projects 5D, 6 and 8C add the `library`, `media` and `analyze` families (decode, encode, render, Lottie, SVG, analysis); a worker never starts a process |
| `fin-errors` | The error catalogue (D51, §19): every error code's class and details type, in per-feature rows, exported as JSON Schema into `@finisher/contracts`; depends on `fin-core`, never the reverse; WASM-compatible; not re-exported by the plugin SDK (#323) |
| `fin` | Agent CLI; links `fin-core` |

- **TypeScript (Effect 4)** owns gateway, contracts, auth, environments, agent runtime, jobs, library indexer, plugin host, hooks, review workflow, broadcast and settings. It has its own SQLite for non-edit state, on local disk.
- **Model types are generated** into `@finisher/core-types`, and CI fails on drift.
- **Design (2026-11-23, #230): a registry is a directory of feature modules and a generated index.** (1) One file per feature, named for the first segment of the names it registers (or a named sub-feature past the file-size limit). (2) Fixed export names per registry, `const` data only and no side effects at load, so the generator never parses bodies. (3) Exhaustiveness is checked inside the feature module by its own types. (4) Order is declared (`ORDER`, steps of 10, ties broken by feature name) where it is observable, else the index sorts by feature name. (5) The index is generated and committed by `scripts/gen-registries.mjs` from file names and text only; nobody edits it. (6) A flat list another language needs is a second generated file (a sorted, one-entry-per-line mirror) derived from the assembled registry, never hand-kept; the first is `fin-core`'s `RPC_METHODS` (`names_rpc_gen.rs`, from the contract's `FinRpcs`). (7) A new entry edits exactly one feature module per layer. Emitters are `scripts/registries/<name>.mjs`, discovered by listing; only unordered generated mirrors and indexes (and two append-only ledgers under their own history checks) carry `merge=union`.
  - **As built (2026-11-26, #230 Task 9): lists without a generated index.** Two build lists follow rules (1), (4) and (7) by discovery alone. The e2e scenarios are the modules of `scripts/e2e/` with a line starting `export const SCENARIO = { order, builds?, deadlineFactor? }` beside `run()`, named for their file and found by listing the directory (`scripts/e2e/scenarios.mjs`; helpers are never imported, and a module exporting `run()` without the declaration is `E2E_SCENARIO_FORM`). They run in `order` (steps of 10, ties by name); `builds` are the `[command, args]` a selected scenario needs beyond the shared builds, each command run once; `deadlineFactor` multiplies `E2E_DEADLINE_MS`. `scripts/e2e.mjs` names no scenario. The library-reader allow list is one `crates/<crate>/clippy-allow.json` per crate, paths relative to the crate, checked by `scripts/check-clippy-config.mjs` (a central or misplaced list, a path outside the crate and a path listed twice are findings).
- **Decided (owner, 2026-11-19; D45):** the public plugin API is a curated, named re-export of `fin-core` types, never a wildcard, with a gate that fails when the public set changes without a recorded host-API feature (D39) or major; there is no second copy of the model. Not built: `fin-plugin-sdk` re-exports the whole `fin_core` crate.
- **Boundary rules:**
  - TS touches project data only through `fin-node`. Small payloads go in, compact diffs come out.
  - Long calls are async; a lint and a test catch synchronous calls on the event loop.
  - Rust detects conflicts; TS turns them into review items.
- **Bundled SQLite. Decided (owner, 2026-11-09, external review #45):** the SQLite that rusqlite/libsqlite3-sys bundle must carry the WAL-reset fix (3.51.3 or later, or the 3.50.7 backport), so the crates stay on a release that bundles it; only if none is published is the fixed amalgamation (public domain) built through libsqlite3-sys's bundling hooks, reproducibly and with correct notices. A test asserts that `sqlite_version()` is at least the fixed release.
- **Build risk:** the napi + Electron prebuild matrix is **not** proven in T3's code (T3's Rust crates are plain sidecar binaries, not napi). It is validated in the spike (§24 #1).
  - **Fallback if napi is problematic:** run `fin-node` as a sidecar process over a local socket with the same API. This costs some latency but changes no domain code.

---

## 8. Agent runtime

### 8.1 Model

- T3's vocabulary: `Thread → Run → Node` (message, reasoning, plan, tool call/result, approval, subagent, usage).
- **Session** = one agent on one branch: provider, model, branch, scope, mode, budget. Sessions are persisted, become `interrupted` on crash, and can be resumed from any device.
- **Subagents** run on child branches. The UI shows the tree.
  - *Superseded in part (owner decision 2026-11-19, D42):* a parent can add a child as a co-writer of its own branch instead of forking (§6.5); review, rollback, budgets and auto-merge gates stay per author. A forked child branch stays the default for independent variants. Until it is built, every child gets its own branch.
  - *Superseded (owner decision 2026-11-19, D43):* once D42 is built, provider-native subagents (the CLIs' own) are allowed; they run under the parent session's credential and budget and are attributed to the parent. A Finisher session remains the way to get a separate author, budget, role and rollback. Until then the Claude Code adapter disallows the CLI's native subagent tools.
- **Decided (owner, 2026-11-19; D51):** a stored tool call has a provider-neutral shape (the Finisher command name and arguments) with the provider's raw form kept alongside, and node kind lists tolerate new values. **Design (2026-11-23, #322), as built:** a `toolCall` node is v2, `{v: 2, kind, commands: [{id, name, argv, args?}], opaque?, more?, raw: {tool, input?}}` (D54 ids, at most 2 KiB besides `raw`); old v1 rows are upcast at read, never rewritten; results carry v2 only and their kind lists are open, requests' closed (agent spec §3.2). The journal's `agent.toolCall` in the same shape is still to come (#322, Task 6).

### 8.2 Providers

- **Adapter contract:** forked from T3's `provider-core` `ProviderAdapterV2` (openSession, ensureThread, startTurn, steer, interrupt, rollback→branch checkpoint, fork, runtime-request responses → `Stream<Event>`).
- **Claude Code (v1):** drives the **user-installed `claude` CLI** in stream-JSON mode (`--input-format stream-json --output-format stream-json`).
  - The Agent SDK is not bundled. Its npm licence is "SEE LICENSE IN README.md", not an open licence.
  - T3's Claude adapter is a reference for event mapping only.
  - Detection, version check and first-run guidance are in onboarding (§21).
  - **Sign-in (owner decision of 2026-11-07):** the user signs in to the unmodified CLI themselves, with the CLI's own flow. Finisher never runs that flow on the user's behalf (it only prints the command), and never opens, copies, stores or proxies the credentials. *Amended by the owner decision of 2026-11-14, "the CLI's own home, as is":* sessions run the CLI on the user's own, already signed-in home (`~/.claude` with `~/.claude.json`, `~/.codex`, or `CLAUDE_CONFIG_DIR`/`CODEX_HOME` from `finisherd`'s environment), with the user's own configuration; there is no Finisher sign-in home, shared sign-in file or per-session provider home. An account change, including one made in the user's own CLI, still stops new sessions until a person confirms (sub-project 7 spec §8.6; Claude Code §4.5 and §28.7).
  - **Risk:** permission callbacks and other control requests must be implemented against the CLI protocol. The spike validates this (§24 #1).
- **Built-in agent (v1):** Finisher's own loop, emitting the same events, on **one OpenAI-compatible adapter** (D30) with two presets: **OpenRouter**, on the key the user pastes (the only agent-provider credential Finisher stores), or a **local** OpenAI-compatible server (Ollama, LM Studio, a user-supplied base URL) that needs no key and may be on loopback, because the loop runs in `finisherd`, not in a sandbox; CLI sign-ins stay with the CLIs. Direct Anthropic and OpenAI adapters are not in v1. More can come via plugins.
- **Codex (v1, bundled):** `codex` app-server shipped with Finisher (Apache-2.0, verified at repo level on 2026-11-02; re-check binary dependencies of the pinned release at bundling time). The user signs in to it with their own OpenAI account or API key, through Codex's own flow; Finisher does not hold or relay that credential. The JSON-RPC client is vendored from T3's `effect-codex-app-server` and pinned to the bundled Codex version, so protocol drift is caught at upgrade time. A user-installed newer `codex` may be selected in Settings.
- More providers come via plugins.
- **Decided (owner, 2026-11-19; D52):** Claude Code and Codex are local-only providers. In the cloud the provider is the built-in loop behind a real `ModelGateway` interface (managed credits, metering), replacing today's concrete `ModelGateway` class that hands out the pasted key. The built-in loop reaches parity where the cloud needs it, first with image tool results so it can see rendered frames. Built (#324): the interface and the image results are designed and recorded in agent spec §4.4 and §10.

### 8.3 Roles, modes, permissions

- **Roles:** name, prompt, model preference, allowed commands, budget. Examples: `critic`, `clip-finder`, `caption-stylist`, `colourist`, `mixer`. Plugins can add roles.
- **Modes:**
  - `plan`: read-only.
  - `draft`: own branch only.
  - `auto`: also renders and runs the critic within budget. It may merge into `main` only where the project's owner policy allows it (D14): off by default, switched on by a human-only setting, and only when the QA gate and the critic both pass; each such merge is audited.
- **Rules:** allow/ask/deny on command patterns, enforced in the command registry for every transport.
- **Layered settings:** `managed` > `local` > `project` > `user` (owner, 2026-11-18; first-class plugins spec §14.0 question 13): a person's choice for one project on one machine beats the project file, matching the built rule layers.
- **Plugin installation is human-only by default.** `fin plugin install` from an agent is `deny` unless the user explicitly allows installs from already-trusted registries. Agents may `search`/`info` and *suggest* a plugin, which appears as a UI suggestion and not as an approval card worded by the agent.

### 8.4 Sandbox: OS-enforced, not just policy

- The working directory is `workspace/<session-id>/`.
- **The agent process tree runs inside an OS sandbox** applied by `finisherd`:

  | OS | Mechanism | Rules |
  |---|---|---|
  | macOS | Seatbelt profile | writable `workspace/` + temp; the CLI process alone also gets read and write on the CLI's own home (below); read-only project; deny `.finisher/` and `assets/` |
  | Linux | Landlock + seccomp (kernel ≥ 6.2, D31; where Landlock is disabled everything runs unconfined with a status warning, D36) | same |
  | Windows | AppContainer with ACLs on `workspace/` | same |

  *As built (7C): sub-project 7 spec §25 and item 22 of §27.* *Amended 2026-11-14 (the CLI's own home; sub-project 7 spec §8.6.3, §4.5, §28.7):* the CLI process, and only it, gets read and write on the CLI's own home (`cli_home`: `~/.claude/` or `$CLAUDE_CONFIG_DIR` with `~/.claude.json`, `~/.codex/` or `$CODEX_HOME`), in place of the per-session provider config dir and the shared sign-in file; the agent's commands (Finisher's shell), hooks and plugins keep it in `deny_read`. On Windows the CLIs run unconfined until the ACL-broker question is answered (spec 7 O10). **The guard:** since the OS sandbox no longer stops the CLI process in its home, a provider file tool whose path lies there is denied in every mode (the `cliHome` rule, spec 7 §7.4), and an instance whose file tool completes without an approval Finisher answered is killed (spec 7 §8.6.2). Code follows once plan 7D Task 19 and 7E Task 9R land. No bubblewrap (LGPL; sub-project 7 spec §8.3). The seccomp half is deferred; agents and hooks get a user and mount namespace that hides the usual socket folders instead.

- Provider permission rules (Claude Code allow/deny, Codex `workspace-write`) are a second layer, not the guarantee.
- **Integrity regardless of sandbox:** assets are referenced by content hash, and the server verifies the hash whenever an asset is used. `.finisher/` and `assets/` are server-written only, so tampering is detected and rejected.
- **Environment allow-list:** `PATH`, `HOME` (the CLI process gets `finisherd`'s own, *amended 2026-11-14*; every other process of the session a per-session one), `LANG`/`LC_*`, `TMPDIR`, `CLAUDE_CONFIG_DIR`/`CODEX_HOME` only when `finisherd` has them (same value), `FIN_SERVER`, `FIN_SESSION`, `FIN_CREDENTIAL` (the path of the session's credential file, never the secret itself; sub-project 5 spec §4.1). Everything else is removed.
- **Token delivery:** `FIN_TOKEN` is **not** in the environment. `fin` obtains a scoped credential from a per-session 0600 credential file inside the session sandbox, or from peer-credential checks on the local socket. Subprocesses cannot inherit it from the environment.

### 8.5 Workspace artifacts

- Agents write SVG, PNG, Lottie JSON, downloads, scripts and notes under `workspace/`.
- `fin asset add` hashes the file, copies it into `assets/` (write-once) and records `asset.add`. `fin asset update` creates a new version. *Amended 2026-11-17 (owner, plan 7G OD3, OD4): a file the user owns is linked in place, as professional editors link media; only a file from an agent's `workspace/` is copied into `assets/`, stored by content. `fin asset update` replaces the asset's file in place (same id); undo restores the old one.* *Decided 2026-11-19 (owner, D40): `asset.update` records a relative location `(root, relative path)`, never an absolute host path, from U2 stage 1.*
  - *Amended 2026-11-18 (owner decisions OD11, OD12 on plan 7G):* `fin asset update` moves the font pins naming the asset to the matching faces of the new file (refused only when a pinned face is missing; undo puts the old file and pins back in one step), so `font.repin` is no longer the only op that moves a pin. A file changed on disk at its path is updated in place by the same op on the same path; there is no separate refresh op.
- **Validation:**
  - SVG: sanitised, rendered by resvg.
  - Lottie: validated against the template-slot schema in v1. Raw Lottie comes after v1.
  - Media: probed, then proxied.
  - Limits on size and type.
- ~~**Provenance:** author, prompt, tool; for downloads, source URL and licence. QA flags assets with unknown licence.~~ *Withdrawn 2026-11-17 (owner, plan 7G OD2): Finisher records no provenance or licence; the files users edit are their own business. Who added an asset is the commit's author and tool call, as for every write.*
- `finisherd` shows unregistered files live in a drafts bin. Network roots are polled.
- `fin workspace gc` deletes only after user confirmation.
- **As built (7G, 2026-11-24; agent spec §11, §29):** `fin asset add|update` link a file the user owns where it lies and place a file from `workspace/` into `assets/` by content (`<stem>-<blake3:16>.<ext>`, copied through private staging, never moved), and a commit naming a `workspace/` path is refused; limits are 2 GiB a placed media file or image, none when it is linked where it lies, and 16 MiB an SVG or Lottie template either way, checked before probing (#869; agent spec §11.1). The drafts bin is the `workspace.watch` stream (the UI is sub-project 9). `fin workspace gc` proposes the list, a person approves it, and the server deletes exactly that list; it never collects a placement any commit named (a residual, agent spec §29.2). *Closed (#731, 2026-11-25):* a gc deletion by any principal that is no person meets a built-in managed ask (`builtin.workspace-gc`) that only an explicit managed `allow` lifts, so a session-less credential gets `APPROVAL_REQUIRED`; a removed session's folder is collected through its tombstone (agent spec §11.1).
- **No offline `fin` (owner, 2026-11-26, #641):** `fin` has no offline mode apart from `fin project rebuild`. Every command that reads or writes a project needs a running server and answers `SERVER_UNAVAILABLE` (exit 5, fix "start finisherd") without one; only commands that touch no project (`fin schema`, help) run without it, and a local refusal (bad arguments, the limits pre-check) may come first. The snapshot backend behind point 10's offline validation (`FIN_OFFLINE_SNAPSHOT`) is a test-build hook (5A Decision 37), not a mode: a release build always talks to the server. So `fin asset add` without a server is `SERVER_UNAVAILABLE` for every file, `--dry-run` included, inside the project folder or not (the fix: start finisherd or the app). The schema-9 plan's offline `--dry-run` that rooted project-folder files (Task 9 point 3) is dropped.

### 8.6 Approvals, cost, saved prompts

- Approval cards can be answered from any device.
- Budgets cover tokens, money and render minutes. *Amended 2026-11-17 (owner, plan 7G OD10): no render-minute budget; a render over 10 minutes of output asks first in `draft` (sp7 §7.2).*
- Cancel keeps the branch.
- **Saved prompts** (`/make-shorts 5`) are the human shortcuts; the CLI stays agent-only.

---

## 9. `fin` — the agent-only CLI

1. **Discovery:**
   - `fin` alone prints a map of under 1.5k tokens.
   - `fin help <group>`, `fin schema <cmd>`.
   - `fin guide [<topic>]` (7G, as built): the role's skill topics, or one topic's text, versioned with the server; the role prompt lists the topics only.
2. **Addressing:**
   - words: `w:182..w:240`, `--quote`
   - entities: `c12`, `t1`, `m3`, `s7`, `face:2`
   - relative and time: `after:c12`, `+2s`, `12.4s`, `00:12.4`, `f300`
   - handles: `r:3`
   - Resolved values are always echoed. A keyed retry, a lost answer found again or a rebased commit echoes what the commit made; a value the commit cannot tell (an edge once later edits moved it) is `null`, never a fresh plan's. A keyed write looks its key up before planning: a committed key is answered from the commit alone (a retry's plan only shapes the echo and never fails the call), and a batch line echoes a committed op only when the op is provably its own (its line suffix, or the only op of its kind and target), never another line's. A retry's `resolved.fonts` lists the font pins the commit holds before the command's own ops, as the first answer did; a retry's `resolved.fonts.notes` describe the project at the current head (#682).
3. **Views:**
   - `fin view` (screenplay-style, `--budget`, `--range`)
   - `fin status`
   - `fin context` (7G, as built: ≤ 800 tokens), `fin budget`
   - `fin library ls|search|status` for indexed libraries
   - *As built (8C Task 20a, 2026-11-26):* `fin transcript show <clip|asset>` (`w:<n>`, text, source and timeline times, the analyzer and models, 2,000 words a page; it reads the analysis cache and never starts an analysis yet), `fin analysis get|marks|status` (thin views of the cache) and `fin models ls|fetch` (`rm` is the console's). Writes over transcripts: `fin transcript cut|keep <clip> (w:a..w:b | --quote …)… [--no-fillers]`, `fin caption import --from-transcript <clip> [--range w:a..w:b]` and `fin caption resync <cap>…`; one that changes nothing answers `kind: noop` and commits nothing.
   - *As built (8C Task 20b, 2026-11-27):* `fin transcript show|cut|keep` start an analysis when none is cached (`analysis.run`, then the artifact read by its ref); `show --no-wait` answers the run (`state: making`, its job); waiting is fin's 90 s bound, then `WAIT_TIMEOUT` naming the job; models still downloading are `MODELS_FETCHING` (exit 5, each model's size, licence and attribution). `fin analysis run (--asset | --clip | --library --fingerprint)` prints the run's answer. `fin caption import --from-transcript`, `caption resync` and `apply`'s paper edits only read.
4. **Writes return deltas only.**
   - **Decided (owner, 2026-11-19; D41):** every read returns the rev it was taken at, and every write sends `seenRev`, its author's branch watermark; `fin` still plans the write at the current head, and a write whose conflict footprint changed in its window (`(min(seenRev, baseRev), head]`, sub-project 4 §4.3) is refused with a conflict naming the author of the record and what changed (§6.5). *As built (2026-11-26, #303, #688):* a write is judged over `(min(seenRev, baseRev), head]` and refused when its rebase would change its ops (sub-project 4 §4.3). A person's `fin` sends `seenRev` from `fin-config.json` or `--seen-rev`, and an agent's is stamped by the server. Every read of branch state answers `rev`, and an eligible read (sub-project 7 §11.2) moves the read cursor once its output is written, `fin look`, `listen`, `log` and `fonts ls --pinned` among them (sub-project 7 §11.2).
5. **Declarative edits:** `fin apply <spec>` (7G, as built: `{version: 1, edits, expect?: {rev}}` committed as one transaction after every edit is validated by the linked `fin-core`; `expect.rev` refuses a moved head with `CONFLICT {reason: headMoved}`); `--dry-run` everywhere. **Paper edits from quotes are not built** (they wait for 8C's `compose::paper_edit`; agent spec §29.2).
6. **Perception:** `fin look --at` (frame with safe zones and caption boxes), `fin look --range --grid` (contact sheet), `fin listen` (text audio summary).
7. **Errors:** `code`, `message`, alternatives, `fix`. No prompts, pagers or colour. stdout = data, stderr = logs. Stable exit codes.
8. **Experiments:** `fin checkpoint`, `fin undo [--to]` (append-only semantics, §6.4), `fin try`, `--idem-key`, `fin note` (7G, as built). One idempotency scope everywhere (principal + project + branch + kind + args hash; a mismatch is `IDEM_KEY_REUSED`) and one timeout budget table (`packages/contracts/budgets.json`): sub-project 5 §3.8–3.9.
9. **Jobs:** `render`, `analyze`, `transcribe`, `gen` return job IDs; `fin wait`; `fin check` runs QA.
10. **Speed:** static binary, local socket, `fin batch` (JSONL; 7G, as built: every composable write, the whole input **one transaction**, one retry key, nothing lands if a line fails), offline validation via the linked `fin-core` (*as built: a dry run with no server at all is a test-build hook only, §8.5's "No offline `fin`"*). **`fin tx begin|commit|abort` is cut** (agent spec §11.2: `fin apply` commits an edit list atomically in one call).
11. **Domain commands:** `fin asset`, `fin preset`, `fin gen`, `fin search`, `fin plugin search|info` (install is human-only by default).
12. **One registry:** MCP tools and plugin command groups are generated into help, schema and MCP.
    - **Decided (owner, 2026-11-19; D54):** the command registry is the single source of `fin`'s contract: each command has a stable id, optional aliases with a deprecation window, and a declared output schema checked in tests; a gate fails on a rename without an alias. **As built (7G batch F, 2026-11-23 and 2026-11-24):** ids and aliases, and declared output schemas for every command but `schema` and `schema.param` (the list is `crates/fin/tests/data/untyped-outputs.txt`, which only shrinks), have landed, as the two *Design* items below describe; the rename gate and the output history gate are Gitea #541, built before the first public release.
    - **Design (2026-11-23, #325), as built (ids and aliases; output schemas follow):** every registry row has an `id` (the first shipped name, frozen from the first public release; equal to the name today) and optional `aliases {name, state: live | retired}`, exported in `fin schema --registry` and `fin schema commands`; `fin` resolves an alias before clap. *Amended (owner, 2026-11-23; Q11, Q12):* an alias lives until the next major release only, and the rename, retire and remove gate (a comparison with the previous release tag) is Gitea #541, built before the first public release; until then no alias may exist (`ALIAS_BEFORE_FIRST_RELEASE`). Agent spec §11.2 has the detail.
    - **Design (2026-11-23, #325), as built (declared outputs):** every registry row declares its success output, from one Rust type that gives both the schema (`fin schema <cmd> --output`; all of them in `fin schema --outputs`, committed as `packages/contracts/fin-outputs.json` and drift-gated) and the check, which every CLI test runs (`test-hooks`, `FIN_TEST_CHECK_OUTPUT`: a key the type lacks, a wrong type or a missing key is `INTERNAL`, exit 6). Exported schemas are open (D39). A command not yet typed is listed in `crates/fin/tests/data/untyped-outputs.txt`, which only shrinks (`UNTYPED_OUTPUT_ADDED` against the merge base); the plugin-command pattern's output is the plugin's (`dynamic`). Which change of a landed output schema is breaking (the output history gate) is deferred to Gitea #541 with the rename gate (owner, 2026-11-23). Agent spec §11.2 has the detail.
    - *As built (2026-11-25, #230; D54 Task 6): one module per feature.* A command's whole row lives in its group's feature module, `crates/fin/src/registry/<group>.rs` (37 modules, each `ORDER`, `COMMANDS`, `ROWS`), so adding a command is that file, its handler and generated files, besides its output type. The row carries its `ord` (registry order is by `(ord, name)`, assigned in steps of 10, a new command taking a free `ord` between its neighbours and renumbering the rows after it when the gap is full; a module's `ORDER` is its lowest `ord` and only orders the index), its `Mark`s (`Path`, `ProjectPath`, `StdinPath`: client file arguments; `PlansDryRun`, `NoIdemKey`: exceptions to the global flags; `Sees`: a read that reports what it shows, D41; a live alias inherits them), its RPC row, its parse `sample` and, if composable, its round-trip `examples`. The emitter `scripts/registries/fin-commands.mjs` writes the index (`registry/index_gen.rs`, stage 1) and `fin-core`'s journal mirrors `CLI_COMMANDS` and `CLI_FLAGS` (`events/names_cli_gen.rs`, stage 3) from the committed `registry.json` and the new `packages/contracts/fin-flags.json` (`fin schema --flags`, every long flag of the clap tree); no export reads a mirror. `registry.json`, `fin-outputs.json`, `fin-flags.json`, the map and `fin schema commands` were byte-identical across the move. Output types stay in the shared `crates/fin/src/commands/*_out.rs` files, with the typed `batch`/`apply` step list (`steps!`, checked against the composable rows) and each output's live invocation (`cli_output_schema.rs`'s `EXERCISED`): moving them per feature is Gitea #765.
    - *As built (2026-11-25, #571; D39): the first sanctioned pre-release breaking pass over the output shapes* (owner decision 2026-11-24): every open output item at once, and the output conventions as a check (sub-project 7 §11.2; `scripts/output-conventions.mjs`, over every `fin` output, RPC result and stream element as one key-type map; the stored agent records' `sessionId`/`child` rename at the wire, so they need no exception; its allow-list, `scripts/output-conventions-allow.json`, holds only scoped exceptions, each with its places and reason: `snapshot.get`'s `project`, `plugin.content.get`'s `formatTemplate` and `captionStyle` (open objects, by coordinator decision), and nothing else since #771). *#771 (2026-11-25, owner ruling): the second sanctioned pre-release breaking pass*, with #740's typing: every media job result `fin` relays is typed (mirrors of `fin-media`'s wire types, `media_result_out.rs`, `media_wire_out.rs`) and its keys that clashed with another output's renamed as the answer leaves (finisherd's `media/wire-names.ts` for `media.look`, `media.listen`, `media.capabilities` and `media.probeDeep`; `fin`'s `media_wire.rs` for `fin listen --json` and `fin render --json`, which answer from the job's stored result), old → new: `look`'s stills `file` → `path` and `plan` → `planDigest`; a GPU adapter's `device` → `deviceId` (`look`'s `adapter`, `media caps`' `gpu`); a job's diagnostics' `resolution` → `resolutionClass` (`look`'s and `listen`'s `stats.media`, as `media probe`'s since #571); `listen`'s statistics `range` → `loudnessRange` and `clipped.firstAt` → `clipped.firstPosition` (a timeline position, never `…At`), a `STRETCH_EXTREME` note's `speed` → `itemSpeed`; `media caps`' codec rows' `profile` → `codecProfile`, an encoder's `exportQuality.guidance` → `qualityGuidance`; `media probe`'s (and `asset reprobe --deep`'s) `hdr.mastering.primaries` → `displayPrimaries`; `render --json`'s `templateRef.version` → `templateVersion`, `video.profile` → `codecProfile`, `video.encoder` and `audio.encoder` → `encoderName`, `audio.rate` → `sampleRate`, `audio.loudness`' `before`, `after` and `target` → `measuredBefore`, `measuredAfter` and `loudnessTarget` (each measurement's `range` → `loudnessRange`), `digests.plan` and `digests.mix` → `planDigest` and `mixDigest`. Typed without a rename: `render`'s `preflight` (its warnings already the one shape), `look`'s `skipped[]` (its `details` its code's facts, an open key beside `code`, `item` and `drawn`) and `library.file`'s `stages[]` (a stage's `version` is the catalogue's `TEXT`, a string like every other `version`). Stored results never change (`media-wire-names.test.ts` and `media_wire.rs` read literal stored results with the old names); #740's one-time approvals (`approved: "#740"`, `APPROVALS`) are gone with the entries they let in. *#740 (2026-11-25): the stored boundary.* fin-core's stored and model types are typed by reference and marked `x-stored` where an output references them; their members stay outside the conventions (stored shapes never change), the marker holds only on a definition `STORED_DEFS` names, and an untyped value under it is still a finding. Every other untyped value, list element and open object in `fin`'s outputs and the RPC results is typed (no output byte changed); `agent.watch`'s node is a union tagged by its `kind`, each known kind with its own payload and an unknown kind's node kept whole (sub-project 7 §11.2). Old → new, per item: **1** `fin schema <cmd>` answers the command's JSON Schema as a dynamic output; an alias's schema carries `x-deprecated` only. **3** a log page counts `opsTotal`/`changesTotal` (one record lists them). **4** a job is named by its id everywhere (`look`/`listen` `{job}`, `render` `{job, state}`, `library.scan` `{job, state}`, not the job view). **5, 7** always-sent nullable keys are required and admit `null` (the schema says both). **18–20** one cache entry shape: `cached` and `job` (null for a hit) always present, thumbs' `files` → `result.files`, the wave's count `levels` → `levelsTotal`. **21** a font file's state is `{cache: {kind, …}}` everywhere, a pin's always present. **22** `fonts pin` of a pinned face says `unchanged`. **23** `job pause|resume` answers `{jobs, dispatch}`: the job's view for an id, `jobs: []` for `--all`; cancelling a job whose run had ended is `JOB_ENDED` (exit 4, `details.state`), and a cancel before the run registers is asked of the run. **24** a library file is `fileId` (a folder `dirId`), null where unknown; a folder's state a closed set. **25** no repeated keys (`diagnostics show`'s `consent.env`, `eval`'s timeline); `diagnostics project` answers `projectId`. **26** times are milliseconds under `…At` (`registry status`' `lastRefreshAt`); a timeline position is never `…At` (a trim's `edgeAt` → `edgePosition`). **27, 30** a session id is `session` (`agent wait|ls` `sessions[].session`). **28** `plugin commands` names the bare id and the version apart. **29** one warning shape `{code, message, details?, fix?}` in `warnings` (library, plugin, registry refresh, SRT import, render, agent rollback's `ROLLBACK_INCOMPLETE`). **31** a registry refresh result is tagged `kind: refreshed | failed` (not `ok`), its view `registryView`. Key renames: counts `<list>Total` (`binsTotal`, `assetsTotal`, `itemsTotal`, `entriesTotal`, `pinnedTotal`, `filesTotal`, `droppedTotal`, `removedTotal`, `recordsTotal` (merge, recover, rebuild), `deletedTotal` (compact), `pluginsTotal`, `advisoriesTotal`, the library stages' `doneTotal`…`skippedTotal`, `approvalsTotal`, `childrenTotal`, `notesTotal`, `triesTotal`, `agent.project.trust`'s `rulesTotal` and `adoptedTotal` (#687 P2's `adopted`), `workspace.gc`'s `foldersTotal`, also in `agent.session.delete`'s `gc` (#731)); maps `byKind`, `byProject`; times `oldestAt`, `newestAt`, `lastScan.endedAt`, `lastRefresh.endedAt`, `progress.updatedAt`, `decisions[].decidedAt`, a stage's `updatedAt`, a note's `createdAt`; references `projectId`/`libraryId` in a job view and a search hit, `principalId` in a review's `requestedBy` and comments; objects named by role where the key is a reference: `review` (review.\*, `reviews` in `review ls`), `installed` (plugin install/enable/disable), `sessionInfo` (agent.session.\*), `branchInfo` (branch create, `branch new`, `try`, `try drop`, `branch default`), `folder` (`library files`), `budgets` (`agent.context`, `fin context|budget`), `branchReach` (job rights), `sourceHead`/`targetHead` with `branchGeneration` (a review plan), `registryView`, `journal` (purge's store); a branch's `createdBy` → `author`; scalar-or-list values are lists with `["*"]` for every one (job rights' `projects`/`libraries` were `"all"`, `whoami`'s `projects`/`branches` were `"*"`, a library's `kinds` was `"all"`), a library's `scan.poll` is `{kind: demand} | {kind: interval, seconds}`, `scan.full` → `scan.fullScan`, `root` (a library's path) → `rootPath`; other renames for one type per key: `resolution` → `frameSize`, a view's token `budget` → `tokenBudget`, a split's `offset` → `cutOffset`, `look`'s `at`/`frames` → `times`/`stills`, `media.caps` `audio` → `audioCodecs`, a proxy's `size`/`decoder` → `dimensions`/`decoderName`, a probe's `resolution` → `resolutionClass`, a template's `audio`/`video`/`version` → `audioCodec`/`videoCodec`/`templateVersion`, TUF `trusted.{root,…}` → `rootVersion`…, `applied.updated` → `updates`, an advisory's `versions` → `versionRange`, `range` → `wanted`, `fallback` order → `fallbackOrder`, repin `from`/`to` → `before`/`after`, `topic.version` → `revision`, a note's `file` → `path`, rollback `archived` → `archivedBranches`, compact's `skipped` reason → `skipReason`, a recover group's `server` → `serverId`, `fin map`'s texts `writeHelp`, `errorHelp`, `pluginsHelp`, `moreHelp`, `apply|batch`'s list of steps `resolved` → `steps`; `workspace.gc`'s list `deleted` → `deletedFiles` (in `agent.session.delete`'s `gc` too, whose `gcError` is an embedded error `{code, message, fix?}`), `agent.rules.localize`'s `moved` → `movedRules`; and from the check over every output together: `fin project status|takeover` and `project.events`' `status` → `projectStatus` (a branch's rewind count `generation` → `rewinds`), a presence item's `state` → `presence` (its `at` → `seen`, the playhead's `rate` → `speed`), a principal's `subject` → `subjectId`, `asset.probe`'s `font` → `fontFile`, a video's `display` → `displaySize`, a template's `fonts`/`slots` → `fontFamilies`/`slotDefs`, the media info's colour `range` → `signalRange`, mastering `primaries` → `displayPrimaries`, audio `start` → `startSamples`, an ignored track's `id` → `trackId`, `plugin.content.get`'s `style`/`template` → `captionStyle`/`formatTemplate`, a font pin's `source` → `fontSource`, `fin render --json`'s `size`/`template` → `dimensions`/`templateRef`, `fin media caps`' `worker` → `workerInfo`, a registry refresh's `applied.revoked` → `revocations`, the consent's `env` → `envPurposes`; an error's `details`, a job's `params` and `result`, an approval's `subject`, `snapshot.get`'s `project`, a review's `subject`, `plan` and actors are typed objects. Inputs and stored records keep their names (a TS record renames at the wire with `Schema.encodeKeys`, a Rust wire type by `serde`). The check sees declared shapes only: not an RPC result typed `Schema.Unknown`, the members of an object typed only `object` under an open key or of a stored type (#740's stored boundary), inputs, error documents or HTTP bodies (sub-project 7 §11.2); since #740 it judges list elements, map values and open objects in every output; an object that names none of its keys, or an untyped value, stands only under a genuinely open key in its own object (`OPEN_OBJECT_KEYS`). Stored shapes never changed (re-check 2026-11-25): stored job results, `events/state.json`'s consent and job rights keep their names, and only the answers rename them.
    - **Decided (owner, 2026-11-20; #331):** `fin look` with no `--size` fits the model's image limit, keeping the aspect; a named `--size` behaves as before. **Design (2026-11-20, #331), as built** (`crates/fin/src/commands/look.rs`): the limit is the long side in `packages/contracts/images.json` (`modelImage.maxSide`, 2000), compiled into `fin` (`images.rs`) and read by the built-in loop's side cap (agent spec §4.4), so the two cannot drift; `fin` scales the timeline's resolution down only (a timeline that fits sends no `size`, as before), the long side to the limit and the short side rounded half up, at least 1 (3840×2160 → 2000×1125). No new flag or output field: each frame's `width`/`height` says what was drawn. The `media.look` RPC is unchanged (no `size` is still the timeline's resolution).
    - **Decided (owner, 2026-11-20; #362):** the default `fin look` frame is also capped at about 1.3 MP (16:9 → 1500×844) and opaque frames are written as RGB PNG. **Design (2026-11-20, #362), as built:** `fin`'s own `DEFAULT_FRAME_MAX_PIXELS` (1,266,000, `crates/fin/src/images.rs`) beside the side cap; the long side is the largest that fits both, the short side rounded half up (3840×2160 and 1920×1080 → 1500×844); a timeline within both still sends no `size`; a named `--size` is sent as given. Agent spec §4.4 has the rule and the byte bound.
13. **Eval harness** scores CLI changes (§22).

**Idempotency, waits and timeouts (owner decisions 2026-11-16, D3 and D4; Batch Q builds them).**
- **One idempotency scope everywhere** (D3): principal + project + branch + kind + args hash, for tx commits, `jobs.submit` and `fin` (the `fin render` command included). A key reused outside its scope answers `IDEM_KEY_REUSED`. `fin` refuses `--idem-key` with `USAGE` on every command that cannot honour it, and a request over the frame cap answers `FRAME_TOO_LARGE` before anything is sent. Sub-project 4 §3.10–§3.11 and §4.1, and sub-project 5 §6.3, carry the details.
- **One timeout budget table** (D4), written by Batch Q, governs the agent tool timeout, `fin` wait defaults, per-call read timeouts, server waits and fin-node's thread pool. `fin` waits default to 90 s or less and end with `WAIT_TIMEOUT` plus a re-run hint; a long server call gets a per-call read timeout of its server wait plus slack; the command registry gets a `mutates` flag separate from `write`; fin-node gets a bigger libuv thread pool (NODE-3, Batch T). Sub-project 5 §6.7 carries the details.
- **Error documents are bounded** (readiness audit CLI-7). `IDEM_KEY_REUSED` from `fin` lists the other commit's first ops (`committedOps`), at most **20** and at most **16 KiB** of JSON together (it stops before the first op that would pass it), and their count (`committedOpsTotal`), beside `txId` and `rev`. An answer `fin` cannot decode is never embedded: the `INTERNAL` document carries its RPC (`tag`), `valueKind` (`object`, `array`, `string`, `number`, `boolean` or `null`), `valueBytes` (the JSON's length) and `valuePrefix`, at most the first **2 KiB** of its JSON, cut at a character boundary. The decode error's own text, which quotes the value it refused, is cut to **512 bytes** the same way (`…` after the cut); every answer `fin` decodes goes through that document (`agent.self`, `agent.self.try`, `plugin.commands`, `history.log`, `tx.get` and the rest), and a branch answered without an id is described in `details.branch` the same way (audit-p review S1).

---

## 10. Hooks

| Event | Default capabilities |
|---|---|
| `SessionStart` / `SessionEnd` | add context, log |
| `UserPrompt` | add context, block |
| `PreCommand` / `PostCommand` | block with reason, add context |
| `PreOp` / `PostOp` | veto, annotate, trigger follow-ups (**cut from v1**, see the pointer below) |
| `BranchReady` | extra QA, gate the critic |
| `PreMerge` / `PostMerge` | enforce policy, notify |
| `PreRender` / `PostRender`, `JobDone` | validate, publish, notify |
| `Approval`, `Notification` | route to phone, Slack, etc. |

- **Replies:** `allow | block | context` by default.
- **`modify`** (rewriting a prompt, command arguments or an op) **is cut from v1** (sub-project 7 spec §9.1, as built in 7F): a hook that rewrote a payload would make what the agent asked and what was committed differ in ways the training record, the audit log and the agent could not see. `hooks:modify` stays a valid manifest permission and grants nothing; a later release can add `modify` with per-hook human-only grants and both payloads in the audit log.
- **Handlers:** commands (JSON on stdin) or plugin handlers (`plugin.hook` jobs). Timeouts and fixed ordering apply. **Configuration is files** (as built in 7F): `hooks` in the managed and user settings files, `finisher.hooks.json` in the project, `hooks.json` in the project's local server data, and enabled plugins' manifests; it is not a settings RPC.
- **Every hook command runs with the same cleared environment, sandbox and timeouts**, whatever its source: user config, project config or plugin.
- **Project-config hooks stay disabled until the user trusts the project**; the trusted hash covers the hooks file and every project file a hook names, and a change disables them again at the next event.

---

## 11. Reviewer

1. **QA gate:**
   - black or frozen frames
   - audio gaps, clipping, loudness against target (§12.7)
   - caption safe zones, overlaps, timing and **alignment drift** (§13)
   - cuts in the middle of a word
   - export spec
   - ~~unknown-licence assets~~ (*withdrawn 2026-11-17, plan 7G OD2: no licence is recorded*)
   - QA profiles are presets.
2. **Critic** (optional per run; on by default in `auto` mode):
   - a read-only session with sampled frames, contact sheet, transcript, QA report and brief;
   - rubrics borrowed from Uncut (intent, stills, motion/jitter, legibility, colour, mix, beat sync) plus hook strength and pacing;
   - fixes come as a child branch; rounds are capped (default 3); a summary lists what is still open.
3. **Markers** (`open/review/resolved`), per-transaction change list with accept/reject, A/B compare. *As built (5E):* the change list, per-transaction decisions, durable rejections and reviewed-only merges are control-plane spec §8; markers and A/B compare are not built.
   - *Superseded in part (owner decision 2026-11-19, D42):* on a branch with several writer sessions, review items are per author within the branch (§6.5; sub-project 5 §8.1). Until D42 is built, one item covers the branch.
4. **Share page:** exported HTML with timecode comments that come back as markers. Hosted links come later through `ShareService`.

---

## 12. Media engine

### 12.1 Codecs

- **Traits:** `Decoder`, `Encoder`, `Demuxer`, `Muxer`.
- **Backends:**
  - macOS: VideoToolbox / AVFoundation
  - Windows: Media Foundation
  - Linux: VA-API (decode; encode for proxies only); NVIDIA on Linux arrives in 6G
  - software: dav1d, SVT-AV1, libvpx; on Linux, AAC decode through symphonia and AAC export through vendored vo-aacenc
- Muxing is in Rust.
- **Export encoders (owner decision of 2026-11-07, sub-project 6 decision 9):** H.264 export uses OS-vendor encoders only (VideoToolbox on macOS, Microsoft's own H.264 encoder MFT on Windows), never a GPU vendor's encoder (NVENC, AMD's or Intel's MFTs, VA-API drivers) even where present. GPU vendors' encoders serve proxies only, which never leave the cache; QA renders and mattes follow the export rule. **Amended (owner, 2026-11-17): exports use a hardware encoder that passed a quality check on that machine, else software.** Allowed: a GPU vendor's MFT, Microsoft's AVC DX12 encoder (`VEN_1414`), VideoToolbox's hardware encoder; each must reach a PSNR/SSIM floor (T5's 38 dB / 0.97, sub-project 6 §13.2) on a check the machine runs and keeps in server data, re-run when the driver or OS changes. A template setting forces software, for when the same encoder on every machine matters. Royalty-free and OS- or driver-provided codecs only, and no H.264 code of Finisher's own, so VA-API H.264 export stays out and Linux keeps no built-in H.264 export. QA renders follow exports; mattes keep the 2026-11-07 rule. Work built under the old rule is not rebuilt; sub-project 6E Batch J changes it. Elsewhere, export is AV1, or H.264 through the codec plugin, so Linux has no built-in H.264 export. There is no built-in HEVC encoding or HEVC export template; HEVC export comes only through the codec plugin.
- No software H.264/HEVC encoders are shipped.
- **Process-based backend trait** for plugin codecs (FFmpeg plugin interface plus conformance suite).
- **Capability report** per machine drives presets and import decisions.
- **Windows HEVC (iPhone footage) mitigation:**
  - Import detects missing HEVC decode and shows first-run guidance: Microsoft's HEVC Video Extensions, or hardware decode if the GPU offers it.
  - The user-installed copyleft FFmpeg codec plugin is offered as a prominent alternative.
  - Affected files remain usable for analysis only if decodable. Otherwise they are listed with a fix.
- **The same mitigation pattern applies on Linux without VA-API/NVDEC.**

### 12.2 Proxies

- **Format:** short-GOP proxies (keyframe every ≤ 0.5 s; all-intra for the scrub tier when the encoder allows) for random access.
- **Resolution ladder:** 540p (scrub and remote clients), 1080p (default preview), originals for export.
- **Encoder fallback order:** OS/hardware H.264 → hardware AV1 → SVT-AV1 (software, slowest; reported in the capability report).
- **VFR sources** are conformed to CFR proxies, and a PTS map is kept so export samples originals correctly.
- Proxies, PCM, waveforms, thumbnails and filmstrips are cached on **local disk**, content-addressed.

### 12.3 Compositor

- **Render graph:** frames → transform/crop/effects/LUT → mask → blend → captions/Lottie/SVG.
- **Native:** export, `fin look`, QA renders. **WASM:** client preview.
- **Frame ingest in preview:** WebCodecs `VideoFrame` → `copyExternalImageToTexture`, one GPU copy. Zero-copy is attempted only if the spike shows wgpu supports it; it is not a requirement.
- It consumes `fin-core::eval` output only.
- Golden-frame parity tests compare native and WASM output.
- **Fallback when WebGPU is unavailable:** server-rendered preview frames.

### 12.4 Captions

- Word timings from the **aligned** transcript (§13) → blocks → line breaking → style preset → per-word animation.
- Platform safe zones drive layout and QA.
- **Decided (owner, 2026-11-19; D48):** a caption preset and its safe zones are copied into the record when applied, so a later release cannot move existing captions; the preset's name may be kept as provenance only. Design: which preset fields the record copies, in the plan that builds D48.
  - *As built (2026-11-24, #316; model schema 10, the first additive step):* applying a preset makes a project style holding every value, its `origin` the preset's name; a zone is copied as the style's `safeArea` (insets at a reference size). Names stored before copying read frozen v1 tables (sub-project 4 §5.5).

### 12.5 Lottie and SVG

- thorvg (worker for export, WASM for preview).
- **v1: dotLottie templates with typed slots.** Raw agent-authored Lottie and its validator come after v1.
- SVG via resvg after sanitisation.

### 12.6 Masks (core primitive, v1)

- `mask` takes alpha from a matte asset (luma-encoded greyscale video), with feather, choke, invert and keyframes.
  - *Superseded (owner decision 2026-11-19, D47):* an item carries a list of masks (matte asset, shape, track matte), open to plugin packs (§6.2). *As built (#314):* the list took its own additive step (model 12), not U2 stage 1's bump; the single matte `mask` above stays beside it as the item's first mask (mode `intersect`), and the entries fold after it in list order (sub-project 6 §11.3).
- Producers are plugins. The background-removal plugin comes after v1. Its model licences are to be verified: BiRefNet (MIT), MODNet (Apache-2.0), SAM2 (Apache-2.0), MediaPipe (Apache-2.0), Apple Vision. **Excluded:** RVM (GPL-3.0; copyleft repo only) and RMBG-2.0 (non-commercial).

### 12.7 Audio (`fin-audio`)

- **Format:** 48 kHz, 32-bit float, internally stereo (mono and stereo sources supported). Resampling at decode.
- **Model** (evaluated by `fin-core::eval`): per-item gain and gain keyframes, fades and crossfades, per-track gain/mute/solo, pan, and an audio effect chain (EQ, compressor, limiter, de-noise as plugins).
- **Ducking rules:** music ducks under speech, using voice-activity artifacts. Rules are configurable presets.
- **Loudness:** integrated LUFS and true-peak measured on export. Normalisation targets come from the format template (for example −14 LUFS / −1 dBTP for social).
- **Native mixer** for export and QA renders. **WASM mixer** in an AudioWorklet for preview.
- **Master clock:** in preview, the audio clock drives the video. Video frames are presented against the audio playback position, and late frames are dropped rather than slowing audio.
- **A/V sync tolerance** is a CI budget: ±1 frame at 30 fps in preview and exact in export.
- Beats, loudness and music/speech classification are analysis artifacts (§13).

### 12.8 Colour and frame rate (v1 policy)

- **Working space:** SDR Rec.709, 8-bit internally for v1 (pipeline types are prepared for 10-bit and HDR later).
- **HDR sources** (HLG, PQ, Dolby Vision from phones) are tone-mapped to SDR at decode:
  - macOS: OS tone mapping.
  - Windows and Linux: Finisher's own GPU tone-mapping shader (BT.2390-style).
  - The source's HDR metadata is kept for future HDR export.
- **10-bit sources** are decoded at 10-bit where the codec allows, then converted.
- **Frame rate:** the timeline has a fixed rate. VFR sources are conformed through their PTS map (§12.2). Rate conversion uses frame blending or nearest-frame, chosen per item.

---

## 13. Analysis (built-ins as bundled plugins)

| Analysis | Implementation | Artifact |
|---|---|---|
| Transcription | Silero VAD (MIT); Parakeet-TDT 0.6B v2 (CC-BY-4.0) for English, whisper large-v3-turbo (MIT, language forced) for other languages; all through ONNX Runtime (§27.4; sub-project 8 spec §8.3). Diarization is cut from v1. | words, silences, fillers |
| **Forced alignment** | wav2vec2-base-960h CTC word spans via ONNX Runtime for every language; starts get a learned boundary correction, ends use the raw CTC span end until 8C re-selects that rule (§27.4; sub-project 8 spec §8.3). | word-accurate timings |
| Scenes | Rust port of PySceneDetect detectors (BSD-3, attributed); optional TransNetV2 (MIT) via ONNX | shot boundaries |
| Semantic search | sentrysearch-style pipeline in Rust: chunk → embed (**local SigLIP2 via ONNX by default**; cloud embedders such as Gemini / Qwen3-VL come after v1, D29) → LanceDB | searchable chunks |
| Reframe | face/subject detection (ONNX) → smoothed tracks → keyframed 9:16 crop | tracks, crop paths |
| Audio | LUFS, music/speech classification, beat detection | loudness, beats |

- **Alignment quality** is gated by §27.4's window: ≥ 95 % of word starts and of word ends within [−125, +45] ms of human labels per supported language; p95 against MFA references is tracked, not gated. Caption QA flags drift.
- All analysis is fed PCM or frames from `fin-codecs`.
- ONNX Runtime runs on CoreML, DirectML or CUDA.
- Models download on demand, pinned by SHA-256, with licences recorded (UX in §21).
- **Library indexing** runs this pipeline over registered libraries in the background (§6.7). Agents can then search and assemble across the whole library.
- **Clip finder:** candidate moments come from transcript, scenes, loudness and semantic hits. The agent ranks them, then spawns a child branch per short, each running paper edit → reframe → captions → graphics → reviewer.

---

## 14. Plugins

*Design (2026-11-15; status updated 2026-11-28):* what "first-class" means and its CI tests, the catalogue of every contribution point, the customisation model (layers, profiles, per-project enablement, the op-log lockfile) and the contract for UI surfaces are in `docs/specs/2026-11-15-plugins-first-class-design.md`. It amends this section only as its batches land (its §11); its owner questions are decided (its §14.0, the plugin UI ones on 2026-11-28). Built so far: the plugin runtime with OS confinement on all three OSes, `analyzers` with the bundled `@finisher/speech` (8C), and the D39, D45–D48 and D53 rows below; its batches P0 and 8I–8L are not (§24).

### 14.1 Principle and kinds

- **Small kernel:** op log, edit engine, compositor, audio, jobs, plugin host, gateway.
- First-party plugins are bundled and use the same API, manifest and registry protocol as third-party ones.
- **Code plugin:** separate process, ~~JSON-RPC over stdio~~ *(corrected 2026-11-19, D46)* the `fin-jobs` NDJSON envelope over stdio (as built in 8B, §27 item 24), versioned host API. Written in Rust, Node, or Python.
  - **Decided (owner, 2026-11-19; D46):** the plugin protocol has its own version, separate from the internal worker job envelope it rides on. *Built (2026-11-22, #312):* plugin protocol 1.0, which a plugin's `hello` must state; files reach a plugin as handles (plugins §3.4, §3.5).
- **Content pack:** data only. Templates, presets, skills, WGSL effects, LUTs.

### 14.2 Contributions

| Area | Contributions |
|---|---|
| Agent | `fin` command groups (server-side expansion, §6.3), skills (progressive disclosure), agent roles, saved prompts, agent providers, critic rubrics, external tools |
| Media | analyzers, WGSL effects (run in the compositor), transitions, LUTs, audio effects, codec backends, importers/exporters, matte producers |
| Generation | providers (§14.3) |
| Templates & presets | caption styles, Lottie templates, format templates, edit-style presets, export presets, QA profiles, ducking rules |
| Extension slots | typed data validated in Rust against plugin JSON Schema |
| Hooks | §10 handlers |
| UI | declarative native surfaces (status items, toasts, badges, state-driven side panes) and sandboxed iframe panels |

**Plugins cannot define primitive ops.**

- **Decided (owner, 2026-11-19; D47):** primitive ops stay kernel (D24), and four vocabularies open to plugin packs: analysis artifact kinds (publisher-qualified names), transitions (kind name plus parameters, two-input shader ABI), masks (a list per item) and generator items (an item kind whose pixels come from a pack shader) (§6.2). *Built in the model (2026-11-22 to 2026-11-24):* publisher-qualified artifact kinds (#313), transition kinds with parameters and the generator item kind (schema 9, #314) and the mask list (schema 12, #314); pack transitions, generators and masks draw with 8H.
- **Decided (owner, 2026-11-19; D48):** the only public effect ABI for WGSL effects is the stage ABI the built-in effects use (multi-pass, with the pixel scale and input textures beyond the source today; its public form adds time, a seed and output larger than the layer, which no built-in has yet); the narrower `fn effect(uv, src)` form and a separately specified "ABI 2" are superseded by it. Caption presets and safe zones are copied into the record when applied (§12.4). *Built (2026-11-24, #316):* presets and safe zones copied on apply, names read from frozen v1 tables; the stage ABI is published with 8H.

### 14.3 Generation providers

- Modalities: image, video, voice, music, SFX, dubbing.
- **First-party providers in v1: OpenRouter and fal.ai** (owner decision of 2026-11-07). The user pastes a fal.ai key; OpenRouter shares the built-in agent's key. Modalities neither catalogue covers (dubbing and voice cloning, unless confirmed at 8G's start) are a known v1 gap, left to third-party provider plugins.
- **Catalog as data:** models, parameter schemas, cost, terms, output licence.
- **Calls:** submit, poll, cancel, fetch. The job ID is persisted before waiting, so a paid call is never re-submitted.
- Credentials are passed per call via `ModelGateway`.
- Outputs go to `workspace/` and are registered with provenance. *Amended 2026-11-17 (owner, plan 7G OD2): registered as assets with no provenance record; who made them is the commit's author and tool call.*
- Budgets and approval rules apply.

### 14.4 Data, permissions, lifecycle

- **Data:** shared-memory frames and PCM; content-addressed outputs.
  - **Decided (owner, 2026-11-19; D46, D53):** files, model folders and runtimes reach a plugin as named handles the host resolves (plain local files underneath today), never as absolute host paths. A plugin's stored data is keyed by plugin + project + subject or session, not by a hash of the caller's rights. *Built:* handles with plugin protocol 1.0 (2026-11-22, #312). **Built (design 2026-11-19, #310):** plugin data is kept as `plugins/pdata/<plugin>/<project>/<holder>/`, the holder the server's owner, an agent session's tree or a credential (plugins §3.3, §5.1).
- **Permissions:** `project:read`, `project:write` (ops only), `media:read`, `net`, `gpu`, `fs:<scope>`, `hooks:modify`. Approved at install by a person; re-approved when an update adds permissions.
- **Isolation:** cleared env, sandbox, scoped credentials (not env), lazy start, crash isolation, timeouts.
- **Third-party code plugins before sub-project 7C** (D8): allowed. Installing one shows a high-risk warning, its permissions need a person's explicit approval, and it never auto-updates. Until 7C's `plugin` sandbox profile exists, the env allow-list, the absence of credentials, brokered egress and the in/out rules are the boundary; the profile is then enforced on every code plugin automatically, with no reinstall.
- **Python plugins:** **wheels only.** The package bundles a hash-pinned lockfile, and `uv` installs with `--no-build` and `--require-hashes`, so no sdist builds run at install.
- **Versioning:** `host-api` range enforced; per-project lockfile pins versions and hashes.
  - **Decided (owner, 2026-11-19; D39, D45):** the host API gets a feature id per catalogue row; a plugin declares the features it requires and the host announces those it has; semver majors remain for removals, and a model bump no longer forces a host-API bump. The host upcasts ops written by an older plugin, so the promise of one major back for at least 12 months (first-class plugins spec §14.0 question 12) holds for writes as well as reads. This replaces the D5 note below that makes the model vocabulary part of `hostApi`. *Built:* feature ids, `requires` and the host's announcement (2026-11-21, #300); the curated SDK surface and the client-op upcaster table (#311), which also upcasts plugin writes (`crates/fin-node/src/plugin_outcome.rs`). Design: the feature catalogue, in the first-class plugins plans.
  - *Owner decision 2026-11-16 (D5):* host API 1.x and the model contract are **pre-release until sub-project 11** publishes the SDKs. Before then: plugins decode model enums tolerantly, and the model vocabulary is part of `hostApi`; `SCHEMA_VERSION` is exported to TypeScript; a change in an op's meaning is a new op or mode, never a reinterpretation of existing records (upcasters only rewrite shapes, §6.6). Breaking changes inside 1.x are allowed while it is pre-release and each is listed in the changelog of `docs/specs/2026-11-15-plugins-first-class-design.md` §3.14.
- **Developer loop:** `finisherd --plugin-dir` (8B), `fin-plugin validate <dir>` (the publisher tool; `fin` does not link the font and catalog readers an offline check needs). The manifest, permissions, plans and approvals of this section are recorded as built in `docs/specs/2026-11-07-sub-project-8-plugins-design.md` §4–5 and §23 (item 17 of §27).
- **SDKs (MIT):** Rust, TS, Python. `fin-plugin-test`; conformance suites for codec backends, generation providers and matte producers.

---

## 15. Registry

- **v1:** bundled plugins, plus **local-folder registries**. **A git registry is a local folder** the user keeps current with `git pull` (or a sync tool): Finisher never runs git and trusts nothing about its history, and TUF refuses a pull that rolls the repository back. The **public signed registry comes after v1**, with the protocol designed and implemented in the client from v1.
- **Package:** a zip archive (`.finpkg`) with the manifest (id, version, licence, permissions, `host-api` range, platforms); copyleft is flagged in the install plan. A package carries no signature of its own: its identity is the hash and length in signed TUF targets metadata, whose custom fields repeat the manifest's id, version, kind, licence and permissions digest.
- **Trust model: TUF** (The Update Framework):
  - Roles: `root` (offline keys, threshold signing), `targets` (delegated per publisher scope `@publisher/*`), `snapshot`, `timestamp`.
  - First-party root: the owner holds 3 offline keys with a 2-of-3 threshold, created in a key ceremony before the first registry is published.
  - This gives key rotation, revocation, freshness and protection against rollback and freeze attacks, all serveable as static files.
  - Publisher keys are bound to scopes by `targets` delegations.
  - Optional Sigstore keyless signing with a transparency log for publishers via CI OIDC (after v1).
- **Local-folder registries** (git ones included) use the same package format and TUF verification as the public registry will. Trust is per root: the owner pins a root (a file or its SHA-256) when adding a registry, with no trust on first use, and the trusted metadata survives removing the registry.

**Rules learned from npm, PyPI and crates.io**
1. No install-time code execution (wheels-only for Python, no build scripts).
2. Versions are immutable; yank only.
3. Publisher scopes, reserved names, typosquat checks.
4. 2FA plus signing, verified through TUF metadata.
5. No plugin-to-plugin dependencies.
6. Permission changes require re-approval; code plugins never auto-update.
7. Signed advisories and revocation.
8. Rollback- and freeze-resistant metadata.

---

## 16. Pairing, auth, security (mirrors T3 Code)

- **Environment:** stable ID plus ordered routes (LAN, Tailscale, SSH, public, Connect).
- **Pairing:** `finisherd pair` or Settings produces a code, QR code or `finisher://pair` link.
  - Links are **one-time** with a **TTL of 10 minutes or less** (secret in the URL fragment).
  - Pairing needs server-side confirmation (the owner approves the device name and role on an existing paired device or the server console).
  - Links are bearer credentials; the UI warns against pasting them into chats.
- **Sessions:**
  - DPoP-bound tokens; WebSocket tickets.
  - Every RPC declares a required scope.
  - Narrow agent and plugin scopes, delivered as credentials and never via env.
  - Devices can be listed and revoked.
  - **Decided (owner, 2026-11-19; D53):** the principal gains an optional `subject` (the person); UI and handlers gate on scopes, never on principal kind, and the kind checks that remain sit behind named predicates; plugin data is keyed by subject, session or credential (§14.4). The open core has no roles or membership tables.
    - *Design (2026-11-23, #309), built:* `subject` is the person the principal is; `agent`, `mcp` and `plugin` principals carry none. The open core mints no subject: `local`, `console` and device principals carry the reserved `OWNER_SUBJECT` (`"owner"`), and records, audit rows and devices name none. The predicates (`packages/contracts/src/principal-is.ts`), the RPC rules' `only` and the client's `mayCall` are in sub-project 5 §3.2. A seam that mints other subjects (D38) is not built.
  - *Note (7H, #581):* an eval session's tag (`agent.session.start` `eval`, plan 7H Decision 12) is taken from a `console` or `local` principal and refused from `agent` and `device`, a kind check behind the named predicate `evalTagRefusal`; `local` may set it, consistent with the local trust model (a local caller is the owner's own machine).
- **Transport:**
  - local socket and `127.0.0.1` locally;
  - TLS remotely with a self-signed certificate pinned at pairing (desktop shell and native clients);
  - browsers reach a remote server only over a route whose certificate they trust (owner-supplied files or a reverse proxy) or over loopback through an SSH tunnel; no ACME client and no click-through (owner decision 3 of 2026-11-07, as the 5B plan `docs/superpowers/plans/2026-11-08-sub-project-5b-pairing-and-remote-access.md` records it; built as control-plane spec §5.5);
  - public TLS when hosted.
- **Certificate rotation:** the server signs a new certificate's fingerprint with the old key before rotating. Paired clients accept it automatically. A lost key means re-pairing, with a clear UI explanation.
- **Handshake:** protocol version (HTTP 426 on mismatch) plus capabilities.
  - *Superseded (owner decision 2026-11-19, D39):* the client states a min/max protocol range in its hello and the two sides negotiate a version inside it. Design (2026-11-19, #299; built): when the ranges do not meet, the hello answers the server's newest version and range without the handshake fields and the prove fails `PROTOCOL_MISMATCH`; a WebSocket client offers one `finisher.v<n>` per version and the server answers the highest it speaks, or 426 with its range (sub-project 5 §3.6).
- **SSH/WSL** launch and forwarding are owned by the desktop shell.
- **Connect relay** is in `finisher-cloud`; it is not in the data path.
- **Secrets:** OS keychain (encrypted file on headless servers and NAS); read only by `finisherd` at call time; never sent to clients, env, plugins (except per-call `ModelGateway` grants), logs or projects.
- **Outbound:** HTTPS only, size caps, allow-lists, hash pins.
- **Audit log:** pairing, tokens, grants, hook blocks, hook modifications, sandbox violations, `auto` merges into `main`. It keeps device names and remote addresses only for pairing, revocation and failed authentication; it is local and owner-only, kept 180 days, and never uploaded.
- **Human-only operations** are human-only from sub-project 5A, through the TTY-gated `finisherd` console until the UI exists. Until sub-project 7C's sandbox, this is advisory against an agent run in a raw shell (it can read the key files); the README's security model says so.
- **Threat priority:** injected agent > malicious plugin > stolen device > network attacker.

---

## 17. Frontend and UX

- **Stack:** React 19, TanStack, Tailwind v4, Base UI primitives (forked from T3 and rethemed), `dnd-timeline` + `@dnd-kit/core`, the legacy timeline helpers adapted, virtualised items.
- **State:** a store per subscription, fed by committed ops replayed through `fin-wasm`; selector reads.
  - **Decided (owner, 2026-11-19; D50):** the server contract gains `project.list` and open/create by id (reopening sub-project 5 owner decision 20, "no project lists"; folder paths remain a local-server convenience), a `ClientContext` on agent prompts (selection, playhead, visible range), the patch-stream subscribe mode, pending ops in the WASM core and the presence channel (§6.6). Built: `project.list` and open by id (2026-11-19, #318) and the patch stream `patches.subscribe` (#320; sub-project 5 §9). Create without a folder is built too (2026-11-20, #318; owner decision: the first `server.projectRoots` entry, named after the project), and `ClientContext` (#319; ids, and `branch`/`rev` built with D41's reads, 2026-11-23: a `read at` line and a "moved since" line from the head read at delivery for a caller and session that may read the branch; control-plane §9). Design (2026-11-23, #319): delivered. The node keeps the typed text and `clientContext`; the provider gets the text, the block, then hook context. Held steers join with the last context; a returned steer keeps its own. Design (2026-11-23, #321): `presence.subscribe` and `presence.update` on the RPC connection, per project; drags, agents, and people's playhead and selection (owner, 2026-11-23); one latest state per connection, 30 updates and 20 sends a second, 10 s TTL, 64 senders, 16 KiB; never stored; not across servers. Built: its server side (2026-11-24), agents' presence and the client (2026-11-27, `2026-11-23-arch-client-additions.md` Tasks 8–9).
  - **Decided (owner, 2026-11-19; D53):** the UI gates what it shows on the principal's scopes, never on its kind. Built (#309): contracts' `mayCall(principal, tag, payload, facts)` for clients to ask, a hint the chain still decides; no client calls it yet (sub-project 5 §3.2).
- **Layout (CapCut-inspired):**
  - **Left rail:** Media/Libraries, Templates, Captions, Text/Lottie, Effects, Audio, Generate, Plugins.
  - **Centre:** preview with direct manipulation and safe zones.
  - **Right:** inspector and agent conversation.
  - **Bottom:** magnetic timeline with a transcript-view toggle.
  - **Branch bar:** chips with status and change preview; compare mode.
- **Libraries UI:** indexing progress per library, offline/online state, search across libraries.
- **Agent experience:** T3-grade conversation; live op highlighting; transaction cards; review mode.
- **Performance budgets (CI):**
  - 60 fps scrubbing on 540p/1080p short-GOP proxies
  - op → visible in LAN clients in < 100 ms
  - 5k items
  - first paint < 1.5 s
  - A/V sync ±1 frame
- **Electron:** pruned fork of T3's desktop (backend manager, protocol, updates, window/menu, settings, SSH/WSL), shipped for macOS, Windows and Linux. Web client in v1.

### 17.1 Internationalisation (D33)

- **Catalogue:**
  - All user-facing text lives in ICU MessageFormat catalogues (`packages/i18n/messages/<locale>.json`), with plurals, select and arguments.
  - The library is MIT/BSD with typed, tree-shakable message functions (Paraglide JS or Lingui; chosen in sub-project 4). `en` is the source locale and the only one shipped at launch.
- **No literals:** a lint gate (`no-literal-string` for JSX, attributes and `aria-*`) fails CI on hard-coded UI text.
- **Message keys are semantic** (`timeline.clip.split`), never English sentences. A new key needs a description for translators.
- **Server and agents never send display text to the UI:**
  - Errors, reviewer findings, op names and notifications travel as stable codes plus parameters; the client renders them through the catalogue.
  - Free text written by agents is content, not UI, and is shown as-is.
- **Formatting:**
  - Numbers, dates, durations, file sizes and lists go through `Intl` with the active locale. Timecode stays locale-independent.
- **Layout readiness:**
  - CSS uses logical properties (`margin-inline-start`, etc.) so RTL works later.
  - No text baked into images or icons. Layouts tolerate +40 % text expansion.
- **Pseudo-locale in CI:** `en-XA` (accented and expanded) renders every screen in Playwright visual QA, catching unexternalised or truncated strings.
- **Separate settings:** UI locale and content language are independent.
  - Content language drives the ASR/aligner choice, caption fonts and shaping (`fin-text`), and hyphenation.
  - *Open (2026-11-27):* no model or settings field holds a project's content language yet; it belongs to the sub-project that adds project settings. Until then 8C's `analysis.run` reads it through an empty seam (`contentLanguageOf`, `apps/finisherd/src/analysis/run.ts`) and a run without a `language` detects it (sub-project 8 §8: from the first 30 s). The field fills that seam; a request's `language` still wins.
  - The CLI (`fin`) is agent-only and English, but returns the same error codes.
- **Plugins** ship their own catalogues under their namespace; the registry manifest declares supported locales.

---

## 18. Licensing and third-party reuse

- **Finisher:** MIT (core, SDKs, protocol).
- **No LGPL/GPL in Finisher's code.** Enforced by `cargo-deny` + a JS licence gate.
- **Exception: the browser runtime of the Electron desktop shell** (LGPL; first decided 2026-11-07 in sub-project 6 decision 2). **Decided (owner, 2026-11-18; Gitea #197):** Electron stays (D10) and the exception is kept, widened from exactly the ffmpeg library to **the browser runtime**: Electron's ffmpeg library (the open-codecs build, with no H.264 or AAC implementation) and the LGPL-licensed files inside the Electron framework (Blink), shipped unmodified as replaceable components that Finisher's code never links or calls. Their notices go in `THIRD_PARTY_NOTICES`, and the run-time library gate lists them (sub-project 6 spec §16). `third_party/runtime.json` keeps `ffmpeg` as bundled and will add the Electron framework with its licence summary. Only the desktop app is affected: the server, `fin` and the media engine contain no ffmpeg. `AGENTS.md` stays unchanged.
- **Claude Code:** never bundled; the user installs it (D28). No licence-gate exception is needed.
- **Codex:** bundled under Apache-2.0, with its licence and NOTICE shipped. Its bundled binary is included in the licence gate and in signing and notarisation.
- **Copyleft plugin repo** (`finisher-plugins-copyleft`): plugins that are copyleft **or pull copyleft dependencies**. Candidates:
  - WhisperX (BSD itself, but depends on ffmpeg via torchcodec)
  - PySceneDetect original (BSD, but its OpenCV/PyAV wheels bundle ffmpeg)
  - sentrysearch (Apache-2.0, but uses ffmpeg)
  - RVM-based matting (GPL-3.0)
  - an FFmpeg codec backend
- **Codec patents:** H.264/HEVC decode via OS or hardware only; H.264 export via OS- or driver-provided encoders only, a hardware one after a per-machine quality check (amended 2026-11-17; was "OS-vendor encoders only, never GPU-vendor encoders"); no built-in HEVC export (D13). AAC on Linux (symphonia, vendored vo-aacenc) waits on counsel's patent check.
- **`THIRD_PARTY_NOTICES`:** T3 Code (MIT, vendored paths), Uncut (MIT, skills/rubrics), PySceneDetect (BSD-3, ported), TransNetV2 (MIT), sentrysearch (design reference), thorvg, resvg, ONNX Runtime, LanceDB, dav1d, SVT-AV1, libvpx, OTIO.
- **Model licences** are recorded and shown at download; non-commercial models are excluded.
- **Fonts:** Finisher bundles and redistributes no caption fonts: catalog fonts are fetched from their source onto the user's machine and pinned by SHA-256 (sub-project 4 spec §5.6), and user fonts are referenced. Project bundles embed only fonts whose licence allows it.
- **Not used:** T3 name, logo and relay, Clerk, Palmier code.
- **Open item:** codec patent posture review with counsel before commercial launch, as part of the "Counsel before release/upload" item (Gitea issue #91).

---

## 19. Error handling

- One typed error shape across Rust, napi, RPC, `fin` and plugins: `{ code, message, details, fix?, class? }` (`class` is stamped by the server from the catalogue).
  - **Decided (owner, 2026-11-19; D51):** error codes with typed details move into one generated catalogue in contracts, the single source for `fin`, the console and clients. **As built (2026-11-24, #323 Tasks 1–2):** the catalogue is `fin-errors` (§7), exported into `@finisher/contracts` (`errors.json`, `src/generated/errors.ts`), and `fin` and the console take their exit codes from it; `FinError`'s `details` are typed by code where a row declares a type (Task 3, below; the rest in Task 4).
  - **Design (2026-11-23, #323):** the source is Rust rows in the crate `fin-errors`, one file per feature (`crates/fin-errors/src/codes/<feature>.rs`, `pub const CODES: &[Entry]`; the index `codes/index_gen.rs` is generated from the file names, `scripts/registries/error-codes.mjs`, #552). A row names a code, its class (`usage` 2, `validation` 3, `conflict` 4, `unavailable` 5, `internal` 6, `denied` 7, `pending` 8: `fin`'s exit) and the `serde` + `schemars` type of its details (`Open`, any JSON object, until typed). A code no row lists is `internal`. `cargo run -p fin-errors --example export_catalogue` exports it and `packages/core-types/scripts/generate-errors.mjs` writes `@finisher/contracts`' `errors.json` (each code's class, feature and details JSON Schema, sorted by code) and `src/generated/errors.ts` (`ERROR_CLASS`, `ErrorCode`, `ErrorDetails`, the Effect schema of each named details type), drift-gated by `scripts/check-generated-types.mjs`; `src/error-catalogue.ts` holds `exitCodeOf`, `classOf` and `isKnownCode`. Codes are append-only: never renamed, never given another class, never reused; a code nothing raises stays as a `retired` row, for stored errors. The ledger `crates/fin-errors/tests/data/classes.txt` (`CODE<TAB>class`) pins every class, `tests/data/untyped.txt` lists the codes still `Open` and only shrinks, and `scripts/check-error-ledger.mjs` holds both against the merge base (a deliberate break is listed in `scripts/error-ledger-breaks.json`). Message texts are not in the catalogue: #202 keys its ICU messages on `error.<CODE>`, with the details fields as parameters. *As built (2026-11-24, Task 2):* `fin` and the console read the catalogue and their own tables are gone. *As built (2026-11-24, Task 3):* writers are strict, readers tolerant. A typed row's details are closed for its writer (`deny_unknown_fields`) and open for readers (the generated Effect structs ignore fields they do not know; the raw `details` keeps them); adding an optional field is additive, removing or retyping one is breaking (D39). `code` stays a plain `string` on the wire and in the type (not `ErrorCode | (string & {})`, so `e.code === "X"` still narrows), so an older reader takes a newer server's code and treats it as `internal`; typed access is by narrowing (`detailsOf(e, code)` returns the decoded details or `undefined`). The server's `finError` is typed by code (details required where the row's schema does not admit `{}`) and `finErrorRaw` takes a relayed or dynamic code. Writers are checked in tests only, at the boundaries: `fin`'s integration tests check every error document `output::error` prints (`tests/support/mod.rs` `finish`, and `cli_offline.rs`'s own runner), and the server checks every error in a frame it encodes, and in every body its HTTP front and media route send (#705), when `FIN_STRICT_ERRORS=1` (set by `vitest.config.ts`, `scripts/e2e.mjs` and `fin`'s test server), answering a refused one as `INTERNAL` with the code, path and reason (over HTTP a 500); production sends an error as raised. Most rows are still `Open` (Task 4 types them per feature). One more break kind exists for codes raised before the catalogue knew them: `{from: "uncatalogued", to: "untyped"}` lets a code the base ledger lacks start out in `untyped.txt`, but only when the merge base's non-test `crates`, `apps` or `packages` sources already hold its literal (one `git grep`), so it cannot admit an invented code; it applies once, since after the merge the code is in the base ledger. A brand-new code still declares its details type. *As built (2026-11-26, #100, #669):* every code raised has a row. The 92 codes raised with none (seeding from the exit tables missed internal-class codes and warnings) got rows at the class they had, `internal`, admitted untyped by that break kind, except `LIBRARY_ROOT_SUSPECT` and `ROOT_DROP_SUSPECT`, `unavailable` (5) as `ROOT_EMPTY_SUSPECT`, and `WATCH_LIMIT`, `unavailable` with the other `WATCH_*` warnings (a `watchReason`, never sent as an error). Strict mode and `fin`'s `finish()` (and `cli_offline.rs`'s runner) refuse a code with no row, a warning's too, so the catalogue cannot fall behind. `fin-errors`' `tests/raised.rs` scans the non-test sources of the crates, the server and the packages and fails on a code with no row: any code-shaped literal in a raise form (the first argument of a call to a name ending in `Error`, `Failure` or `error`, `finErrorRaw` or `warn`; a `code` key's value), and one with an underscore wherever a value is chosen or handed on (any call argument, a `=>` result, `return`, a ternary's branch, `??`, a block's tail, a binding or an assignment); an environment variable read and a prefix are skipped. A literal that is no code where it stands is listed in `tests/data/not_codes.txt` with its file and reason, and holds in that file only. Codes built at run time, relayed, or held in arrays and object values are left to strict mode. Tools with their own error vocabulary (`fin-plugin` and its registry editor, the plugin test harness, the eval runner) are not scanned. *As built (2026-11-25, Task 3b; owner yes 2026-11-23):* the server stamps an optional `class` (its catalogue row's) on every error it sends: a request's or stream's failure, a job row's `error` and `itemErrors`, a node's or event's error, every object the strict walk finds except the entries of a `warnings` list, which stay `{code, message, details?, fix?}`. One function does it (`apps/finisherd/src/strict-errors.ts` `wireJson`) as the protocol writes a frame (`protocol.ts`) and as the HTTP front and the media route write a body, after the strict check, so a substituted `INTERNAL` is stamped too; it exists only in the text sent, never in a stored row or the journal. A code the catalogue does not list gets none; a plugin's own code reaches the wire as `PLUGIN_COMMAND_FAILED` and carries that row's class. Reader precedence: a reader's own row wins; the wire class is used only for a code it does not know; an unknown class value, or none, is `internal` (`classOf`/`exitCodeOf(code, wireClass?)`, `fin`'s `output::exit_code(code, class)`, which also exits by a nested job error's or preflight refusal's class). The preview, which loads nothing of Effect, reads the code→class table from `src/generated/error-class.ts` (an Effect-free generated file that contracts' `generated/errors.ts` re-exports and `@finisher/contracts/error-class` exports; the preview has its own generated copy, as its browser build emits relative imports only, both drift-gated): a known code keeps its retry rules, an unknown one stamped `unavailable` is retried and any other is final.
- Worker crashes become retryable job failures.
- Hooks and plugins time out visibly.
- Provider failures mark sessions `interrupted` and resumable.
- Storage errors (lease conflict, sync-conflict copies, offline library) are typed, with recovery actions.

---

## 20. Portability: project bundles and remote ingest

- **Project folders are portable by sync** (§6.7). Opening on another machine imports segments.
- **Bundle export** (`.finisher-bundle`): op-log snapshot + segments, assets, optionally sources, and embeddable fonts. Proxies and caches are excluded because they can be regenerated. **Import** rebuilds the database and re-indexes in the background.
- **Relinking:** sources are matched by fingerprint and then full hash across registered libraries. Library roots are mapped per machine (for example `/Volumes/NAS/Media` ↔ `\\nas\media` ↔ `/mnt/media`), stored per server, not in the project. A library's root belongs to one server; its aliases (the other machines' paths of the same root) resolve paths for the system only (`locate`) and never grant reach: reading a library file from a project needs a catalogued row (control-plane spec §7.8, 5D plan Decision 47).
  - **Decided (owner, 2026-11-19; D40):** an asset's full BLAKE3 hash is required before it leaves the machine, bundle export included; the sampled fingerprint drops mtime, and records hold `(root, relative path)` locations (§6.2, §6.7). Not built.
- **Remote ingest:** chunked, resumable uploads from a client to a remote server's project `sources/`, with progress and integrity checks.
  - **As built (plan `docs/superpowers/plans/2026-11-28-remote-ingest.md`; control-plane spec §5.15):** only a paired device may upload (scope `project.ingest`, human-only). `ingest.begin|resume|status|list|cancel` own the session; the bytes go over `PUT|HEAD /ingest/<sessionId>` on the media path, outside the HTTP front's 16 KiB cap, with the session-bound `Ingest-Token` header (alive until the session ends), `Ingest-Offset` and a per-chunk `Ingest-Chunk-Hash`. The server stages them under `<server-data>/ingest/<sessionId>/`, checks each chunk and then the whole file against the declared full BLAKE3 (D40), and places the file write-once as `sources/<stem>-<blake3:16>.<ext>` by handles from the project root (no link followed; the one temporary is `.~fin-<ulid>.tmp`). `done` answers a schema 9 `location {root: project, path}`, `fp2` and `contentHash`; `asset.probe` reuses that hash above 256 MiB, then `asset.add` imports as for any file. `server.hello` lists `ingest.begin` (D39), and `canImportRemotely` makes clients hide import until it does. Codes: `INGEST_NOT_FOUND`, `INGEST_OFFSET`, `INGEST_BUSY`, `INGEST_PAUSED`, `INGEST_CHUNK_HASH`, `INGEST_HASH_MISMATCH`, `INGEST_QUOTA`, `INGEST_TOO_MANY`, `INGEST_PLACE_REFUSED`, `INGEST_EXPIRED`, plus `ASSET_TYPE_UNSUPPORTED` and `PATH_NOT_ALLOWED`. Settings `server.ingest {reserveBytes, reservePercent, idleHours, maxAgeDays, chunkBytes}` (defaults: keep max(10 GiB, 5 %) of the volume free, 48 h idle, 30 d absolute, 16 MiB chunks; no byte cap per file, device or server; a device cannot write them).
  - **Validation** (integration commit `af0d6ccc7`; the ingest test binaries run by name, because `cargo test -p fin-node` with a name filter builds fin-node's lib test, which does not link outside a Node process on macOS and Linux):

    | Host | `fin-probe` `ingest_place` | `fin-node` ingest binaries | vitest `apps/finisherd/test/ingest` | `pnpm e2e ingest` |
    |---|---|---|---|---|
    | macOS arm64 (APFS, case-insensitive) | 31/31, with `case_only_name_difference` | 58/58 (`ingest_cleanup`, `ingest_finish`, `ingest_staging`, `ingest_staging_serial`; `FIN_REQUIRE_SERVER=1`) | 160/160 | pass |
    | Linux x86_64 (6.8, ext4) | 33/33 | 60/60 | 160/160 | pass |
    | Windows 11 x64 (NTFS) | 23/23, with `windows_reserved_names_sanitised`, `trailing_dots_and_spaces_sanitised`, `cross_volume_copy`, `a_substituted_temp_is_not_published`, `sweep_temps_by_handle` | 53/53 | 160/160 | pass |

  - **Not covered on Windows:** ten `ingest_place` tests are `cfg(unix)` and do not build there, among them `swapped_sources_symlink_cannot_redirect`, `sources_symlink_refused`, `ancestor_swapped_for_link_refused` and `case_only_name_difference`; no junction or reparse-point variant of them exists, so Windows' link refusal for `sources/` rests on the handle-relative placement code, not on a test (#1104).
  - **Not run:** Linux on SMB, NFS and exFAT (no validation host with those mounts). The checked-rename fallback on the folder handle is covered by the hook-driven tests that refuse both the no-replace rename and hard links.
  - **Unmeasured (plan Decision 6's residual):** a sync provider may evict a placed file to a cloud placeholder (`fsio::is_placeholder`); whether the hash reuse (`sameStat`) still matches an evicted file is not measured, and a mismatch costs one rehash.

---

## 21. Product plumbing

| Concern | v1 decision |
|---|---|
| Telemetry | D34 (§21.1): a local event journal with consent per purpose (diagnostics, training), a per-project never-collect flag and documented, versioned kinds. Basic diagnostics is on by default with an opt-out; training content needs an explicit opt-in by a person, which an agent's `fin` cannot give (§21.1). No network upload in v1 until the uploader sub-project ships |
| Crash reporting | Panics and uncaught errors are `error.panic` journal events (§21.1). Under diagnostics they hold metadata only: the repo-relative `file:line` (or none, for a third-party location), a keyed hash of the scrubbed message, the process and the thread; no backtrace frames. The scrubbed message itself is training content. Minidumps from Electron, server and workers come with the uploader, under the same consent |
| Model downloads | Guided first-run: shows size and purpose, resumable, verified, pausable; app usable before models finish; offline after download |
| Offline clients | Read cached projections; edits queue only while the local embedded server is reachable (no client-only offline editing in v1) |
| Localisation | All UI strings externalised from day one (ICU messages); English at launch |
| Accessibility | Keyboard-operable timeline and inspector, focus management, screen-reader labels for controls, reduced-motion setting |
| Updates | Electron auto-update; `finisherd` and worker binaries ship with the app and are version-locked to it; headless servers update via package or Docker image; protocol version and capabilities prevent mismatches |
| Onboarding | Codex sign-in by the user through Codex's own flow (bundled); detect Claude Code (optional; the user signs in to it themselves); paste an OpenRouter key (optional), add a library, take a sample project tour, explain the codec capability report |
| Minimum platforms | D31: macOS 26+ Apple Silicon only (no Intel Macs; hardware minimum the M4 MacBook Air, 24 GB, owner, 2026-12-03); Windows 11 x64 with a WebGPU-capable GPU; Linux glibc 2.35+ and kernel 6.2+. Machines below minimum fall back to server-rendered preview or headless use |
| Distribution | D32: notarised DMG, signed Windows installer, AppImage/deb/rpm, server Docker image; auto-update; no app stores in v1 |
| Indexing cost and privacy | D29: local embeddings only in v1. Cloud indexing (after v1) shows an estimated cost and upload notice per library before starting |

### 21.1 Diagnostics and training data (D34)

**Why.** Finisher collects data for two purposes: to improve the app (**diagnostics**), and to fine-tune an open-weight model on video editing, i.e. what belongs in an edit and what does not (**training**). Training includes everything that goes through an LLM. This section fixes the plumbing so that later sub-projects only add sources, the uploader and the dataset builder, never a rewrite. Implementation plan: `docs/superpowers/plans/2026-11-07-diagnostics-and-training-data-hooks.md`.

**Phasing**

| Phase | Delivers |
|---|---|
| Now (sub-project 4C branch) | Envelope, kinds and the payload enum, the journal and its blob lifecycle, consent and the project flag, the first sources (edits and history with their outcomes, intents and actors, `fin`, RPC, eval, fonts, errors, sessions), `fin diagnostics`, and the upload view (`export --as-upload`). No uploader, no network |
| Sub-project 5A | Sources and actors from principals; export of content, purge, `project default` and consent changes human-only (the console confirms them: y/N, or the target's name typed back for a purge, with the server's challenge code sent by the console itself); exports redacted unless they ask for content, which only a person may (built, §27 item 18) |
| Sub-project 7 | Fills the reserved agent kinds (turns, tool calls and results, edit verdicts) and sets `FIN_CALL` |
| Sub-project 9 | `ui.*` events, the UI's actor on commits, the onboarding consent question (content, no pre-selected answer) and the diagnostics notice, a "what we collect" page |
| Sub-project 10 | `review.*` verdicts (marker resolve, accept/reject per transaction) |
| Sub-project 11 or the cloud phase | The **local** dataset builder (below); the uploader (its trait, batching, backoff, cursor), which ships the builder's examples and the upload view's metadata entries; the receiving service; the first-upload notice |

**Events are data.** One envelope, versioned, with its types in `fin-core::events` (pure: no clock, no randomness; the emitter supplies `id` and `ts`) and the TypeScript types generated like every model type. In memory a payload is one variant of a closed enum, serialised on the journal's writer thread:

```json
{"v":1,"id":"01JC…","ts":1794571200123,"session":"01JC…","source":"finNode",
 "kind":"log.commit","kv":3,
 "consent":{"rev":3,"purposes":["diagnostics"],"basis":"default"},
 "ctx":{"project":"01jb…","branch":"br1","txId":"01JC…","author":"k1:3f…",
        "actor":{"kind":"agent","session":"01JC…","call":"k1:9a…"}},
 "payload":{"record":"edit","outcome":"rebased","baseRev":41,"rebasedOver":2,"ops":{"item.trim":1},"micros":812}}
```

- `v` is the envelope version; `kv` the version of the kind's payload. Kinds are `domain.verb` (lower camel case within a segment) from one closed registry in `fin-core`; version 0 marks a **reserved** kind whose payload may still change.
- `session` is the emitting process run (ULID), bracketed by `session.start` and `session.end`. `source` ∈ `fin`, `finisherd`, `finNode`, `ui`, `agent` (additive later). `console` and `mcp` were added by 5A. The server sets `source` from the connection's principal (`local` and `agent` → `fin`, `mcp` → `mcp`, `console` → `console`, `device` → `ui`; sub-project 5 spec §3.4), never from the payload or the transport.
- `ctx` links an event to the op log: project id, branch id, `txId`, the author as a keyed hash, and the **actor** (`user|agent|plugin|system|unknown`, with the agent or UI session and the tool call). `fin` sends its actor in the headers of every RPC request (`FIN_SESSION`, and `FIN_CALL`, the tool-call id an agent harness sets), so commits carry it too; a commit without one has actor `unknown`. Only a `local` principal's headers set the kind and session: an `agent` or `mcp` credential is always `{agent, session: <its id>}` and only its `call` comes from the header (5A).
- Ids are stored raw only when they are ULIDs; any other id (an idempotency key, a session name) is keyed-hashed.

**Field classes.** Every payload field has exactly one class, in its type and in the JSON Schema (`x-fin-class`):
- **`meta`:** numbers, booleans, closed enums, error codes, ids, keyed hashes, repo-relative source locations (`crates/…`, `apps/…`), coarse platform facts (OS family and major version, arch, core count, memory bucket), and **names** (commands, flags, RPC methods, media extensions), which come only from code or static tables, never from user input. Payloads cannot hold a free-form string as `meta`; a schema test enforces it.
- **`scrubbed`:** free text authored by Finisher code (error and panic messages) with absolute paths, the home and server-data directories, the user name and the host name replaced by placeholders *before* it is written.
- **`content`:** user text, captions, transcripts, file and library names, prompts, model outputs, tool arguments and results, media hashes, edit intents (the ops of a transaction), error messages, and frames and audio. Each content field names its kind (`userText`, `caption`, `fileName`, `prompt`, `modelInput`, `modelOutput`, `toolArgs`, `toolResult`, `mediaHash`, `txIntent`, `errorMessage`, `frame`, `audio`). Content is scrubbed too where it is Finisher's text.
- **Large content is a blob:** `BlobRef {hash, bytes, mediaType}`, only inside a content field, with the bytes in `<server-data>/events/blobs/<hash>` (keyed, content-addressed). A blob lives exactly as long as an entry references it: purge, retention, the size cap and `never` remove it with its last entry, by reference counting at rotation and purge. Frames and audio are always blobs; nothing writes one in the first phase, and a later sub-project adds their sources.
- **Never stored, in any class:** raw paths (a path becomes `{root: project|library|workspace|serverData|other, ext, hash}`), host names, IPs, MAC addresses, user names, serial numbers, credentials, raw `fin` arguments.
- Keyed hashes are BLAKE3 keyed with a per-install key (`events/key`, 0600), so they join records on this machine without being reversible by dictionary elsewhere. `purge --all` deletes the key.

**Consent** (owner decisions of 2026-11-07)
- **Two tiers.**
  - **Basic diagnostics** is metadata only. It includes edit outcomes: which ops an edit used, and whether it was kept, undone, reverted, rebased, deduped or conflicted. It serves both purposes: improving the app, and training on metadata alone. It is on by default everywhere (desktop, headless, Docker) with an opt-out, and is disclosed in the terms, the privacy notice and a first-run notice. It holds no content, but the absence of content alone does not establish legitimate interest (GDPR Art. 6(1)(f)): that basis holds only with a documented purpose, necessity and balancing assessment, which counsel reviews with the rest of the consent model (Gitea issue #91, "Counsel before release/upload", D34). Storing it on the device (ePrivacy Art. 5(3)) is already a counsel item; whether *uploading* diagnostics needs consent under ePrivacy is a further counsel question.
  - **Training content** adds captions, transcripts, prompts, LLM conversations, edit intents, error messages, file names, media hashes and, later, sampled frames and audio. It needs an explicit opt-in **by a person**: the onboarding question (sub-project 9, no pre-selected answer), a hand edit of `privacy.training` in `settings.json`, or `FIN_TRAINING=on` in `finisherd`'s own environment. Until then training is `undecided` and records no content. The build default can never turn it on; a test enforces it.
  - **Agents cannot opt in.** `fin` runs in the agent sandbox, so `fin diagnostics consent training` accepts only `off` and `unset`, and `on` is a usage error that names the ways in. The `diagnostics.consent` RPC refuses `training: on` from every principal but a `device` (the app's onboarding question), the server's console included (`CONSENT_UI_ONLY`). The sandbox's env allow-list does not pass `FIN_TRAINING`.
  - **Prior art.** Cursor's and Copilot's individual plans train on code by default and are criticised for it; their business plans default off. Zed keeps telemetry on and takes training data only by opt-in, and VS Code sends telemetry by default with a notice. Finisher follows Zed for content and VS Code for metadata, because footage, faces and voices are riskier than code (Art. 9).
- `<server-data>/settings.json` `privacy: {diagnostics: on|off, training: on|off, retentionDays, maxMiB}`, written by `diagnostics.consent` and `fin diagnostics consent` through a settings writer that changes only those keys and keeps everything else in a hand-edited file. An absent key takes the build default and records `basis: default`; a present one `basis: user`.
- Env overrides (`finisherd`'s): `FIN_DIAGNOSTICS`, `FIN_TRAINING` (`on|off`, `basis: env`); `DO_NOT_TRACK=1` forces both off. Off always wins over on. `fin` also honours its own `DO_NOT_TRACK` and `FIN_DIAGNOSTICS=off` and then sends nothing.
- The journal opens with the consent already resolved from the settings and the env, so nothing is written before they apply. An unreadable `privacy` section keeps the last good settings; only before the first good read does it mean both off (fail closed, as with fonts).
- **Training implies content; diagnostics never does.** With only diagnostics on, content fields are removed at write time and training-only kinds are written as their metadata part. The writer applies the consent in force when the entry was recorded **and** when it is written, so content queued before a withdrawal never reaches disk. Content entries always carry `basis: user` or `env`, never `default`.
- **Per project:** `finisher.project.json` `collect: "never"` (absent means "follow each user's settings"). It travels with the folder, so every collaborator's server honours it when it re-reads the file. Setting it needs the writer lease; clearing it is human-only once permissions exist (sub-project 7). While a project's flag is unknown (the project is not open on this server), new entries for it are dropped, but nothing is purged. An explicit `never` purges that project's entries and blobs from this server's journal, and the built examples derived from them (see **Dataset builder**); each collaborator's server does the same when it sees the flag.
- **Off means off.** When no purpose is on, nothing is recorded anywhere: no file, no directory, no in-memory ring. The gate is one atomic load before a payload is even built. Normal stderr logs are unaffected.
- Each entry carries the consent it was written under (`rev`, `purposes`, `basis`). Changes are journaled as `consent.changed` on a path that never drops, under the old consent, just before they take effect. **The upload view re-checks current consent per entry**: withdrawing a purpose stops the upload of everything already recorded for it, and deletes the built examples derived from those entries (see **Dataset builder**).

**The journal** (`fin-journal`, linked by `fin-node`)
- **One writer per server data:** `finisherd` (the `fin-node` journal). Other processes send events to it: `fin` over the local socket, the UI over the WebSocket later. Offline `fin` records nothing.
- `<server-data>/events/j-<yyyymmdd>-<ulid>.jsonl`: one JSON object per `\n`-terminated line, append-only. Files rotate at 8 MiB or a day; an idle file is closed by the hourly caps pass once its day has passed, so retention reaches its entries too. Retention defaults are 30 days and 128 MiB in total, blobs included, oldest first: files are in write order (their ULID, which stays monotonic when the clock goes back), the age cap removes every closed file past it and the size cap the first written. An entry of another envelope version is unknown to readers, like an unknown kind.
- **Crash-safe:** a torn last line is truncated on open and skipped by readers; closed files are fsynced; a blob is on disk before the line that references it; a panic or shutdown flushes synchronously, with a timeout.
- **Never blocks editing:** emitters enqueue onto a data channel bounded by entries and by bytes. A full channel drops the event and counts it (`journal.dropped`). Consent, project policy, purge and export use a separate control path that never drops. A failing disk suspends the journal and editing goes on. A writer thread serialises, batches and flushes every second or 64 KiB, and owns every file operation, purge and export included. Data never wakes it (a wake would cost every commit a cross-CPU interrupt): it parks until its flush timer, unless 64 KiB are in flight or a control message arrives, so an entry reaches disk within ~2 s (two flush intervals) at worst.
- **High-rate signals are aggregated:** RPC and eval timings become per-minute histograms (`rpc.stats`, `eval.stats`), not one event per call. Streaming RPCs (`ops.subscribe`, `project.events`) are not timed.
- **Cost is measured** (`journal_cost`): disabled emit, enqueue latency, writer throughput, and the commit-path overhead in `fin-node` with diagnostics and with training on. The budgets live in the plan.

**Kinds now:**
- `session.start|end|unclean`, `consent.changed`;
- `log.commit`, one per attempt to append to the op log (edits, undo, redo, merge, pick, revert, checkpoint, branch create and set, recovery), classified in `fin-node` from typed results and the store's dedupe signal: `record` with the txIds it links to, outcome `accepted|rebased|deduped|noOp|conflict|refused|dryRun`, error code, op-kind counts, `baseRev` and the number of revs it was rebased over, conflict codes and duration; with training, also the intent as committed (or as requested, on failure). No state snapshot is stored: a training example's context is only what was captured under training consent (see **Dataset builder**). The intent keeps `seenRev` as stamped and a rollback's `stack` as a keyed hash (an agent session's stack, `agent:<role>:<session>`, the same hash as that author; the owner's stack the hash of its name, `owner`); `subject` is not journaled until the identity seam (#658). `log.commit` is at version 3 since #645; v2 lines are read as v3;
- `cli.command` (registry name, flag names, keyed `argsHash`, duration, exit code, error code, online, dry run, txIds);
- `rpc.stats`, `eval.stats`, `fonts.fetch`, `storage.state`, `error.internal`, `error.panic` (location and message hash; the message as content), `journal.dropped`.

**Agent kinds (sub-project 7):** the v0 reservations are replaced by version 1 of `agent.session`, `agent.turn`, `agent.toolCall` and `agent.toolResult`, the new `agent.approval`, and the retirement of `agent.editVerdict` (verdicts are `review.verdict`); `agent.toolCall` is at version 2 since #322 (D51: the call's neutral kind and command ids; v1 lines are read as v2). The kinds, their provenance fields, the agent-trace store that holds their content and the join to commits are in `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §12 (as built by 7A, §24), which wins over this document.

Also reserved: `ui.action` (9) and `review.verdict` (10).

**"Show me what's collected."**
- `fin diagnostics show` gives the consent and its basis, the project flags, the files, blobs and sizes, counts per kind, the oldest and newest entries and the drops.
- `fin diagnostics export [--since] [--project] [--kind] [--limit] [--as-upload <purpose>]` writes JSONL to stdout. `--as-upload` shows exactly what an uploader would send now.
- `fin diagnostics purge (--all | --project <id> | --before <date>)` (it also deletes the built examples derived from the purged entries); `fin diagnostics project never|default`. Nothing a purge covers is written after it: `--all` also drops the open stats window and the drops not yet reported, and `--before` drops each of them when it began before the cutoff (neither can be split at the cutoff, so it errs toward removing; #358, #995).
- The same calls are RPCs for the UI. Until sub-project 7, exporting content, purging and `project default` are open to `fin` too, so an agent can read the user's recorded content; content is served only to the `fin` and `ui` sources.

**The upload view (no network now).** `export --as-upload <purposes>` (`Journal::export` with an upload filter) is the contract a future uploader ships: closed files only, entries whose stamped purposes and the **current** consent share a purpose, projects not `never` or unknown now, content and blob references removed unless training is both current and stamped. The uploader sub-project adds the `Uploader` trait, batching, a cursor per uploader (at least once, deduplicated by event `id`) and pseudonymisation of project, branch and tx ids with its own key before sending. It reads through this view, so nothing in the journal changes.

**Dataset builder (planned, out of scope now).** It runs **locally**, on the user's machine, over the journal and the agent-trace store only. **It never reads the op log**, so it sees only what was captured under training consent (`crates/fin-dataset-inputs` reads the journal's `events/` and `agent-traces/` and links nothing else; `scripts/check-crate-deps.mjs` enforces it). The uploader ships the examples it built, plus the upload view's metadata entries; raw journals, trace stores and op logs never leave the machine.
- **Decision (2026-11-09, owner): consented capture only.** A training example's context is whatever the journal or the agent-trace store recorded at event time under training consent, and nothing rebuilt afterwards. Rebuilding the state at `log.commit.baseRev` from the op log would re-read project content (captions, file names, footage identity) that no consent covered and that purge, withdrawal and `collect: never` do not reach.
- **Example:** the instruction (the agent turn joined by `actor.call` and `txId`, or the `fin` command), the intent, and the **context captured with the edit**. For an **agent edit** the context is the agent's own `fin view` output and other tool results for that call, read from the agent-trace store (sp7 §12). For a **human edit** it is the ops, the intent and the label only: no state is reconstructed.
- **Possible later extension (sub-project 11):** capture a redacted context at event time, under the same consent, so human edits can carry a view too. **Rejected:** per-entity provenance filtering over the op log (tracking which entities each consent covered): it would put the op log back in the builder's inputs and make every purge a graph problem.
- **Examples are a regenerable cache** keyed by their source entry ids (journal entry ids and trace-store ids). Purge, consent withdrawal and `collect: never` delete every example derived from an affected entry and drop it from each uploader's cursor, so a withdrawn entry cannot be uploaded later in a built example; regenerating from what remains is always possible.
- **Label:** kept, undone or reverted (a `log.commit` with `record: undo|revert` naming that txId, and how soon), merged into `main`, branch abandoned, or a conflict and its resolution (the next commit by the same actor on that branch), plus agent edit verdicts.
- Pairs of kept and undone edits from the same context give preference data. Exports are versioned and licence-tagged, and only made from entries recorded under the training purpose.
- **Training targets (owner decision of 2026-11-07, sub-project 7 decision 1):** human edits and model outputs, **closed-model outputs included**, may be training targets. This goes against the recommendation (human edits and open-weight outputs only), and closed-model providers' terms forbid using their outputs to train other models.
  - **Counsel before the first training run or upload** is mandatory and recorded as the gate `training.closedModelTargets: pendingCounsel|cleared|excluded`, default `pendingCounsel`, set only by a person after counsel's review and audited (sub-project 7 spec §12.7). While it is `pendingCounsel` or `excluded`, the dataset builder and every upload path drop each example whose target comes from a closed- or unknown-weights turn, and refuse a run that needs them.
  - **Reversible by design:** every example is tagged with its model provenance, `{provider, model, harness}` plus the weights class (`open|closed|unknown`), taken from `agent.session` and `agent.turn`; a person's edit has no model. Closed-model targets can be filtered out later without re-collection.

**As built (plan D, D1–D7, 2026-11-07).** The plumbing above is implemented on the sub-project 4C branch; the commit messages have the per-task detail.
- **Crates and seams:** the model in `fin-core::events` (20 kinds: 13 v1, 7 reserved v0); the journal in `fin-journal` (writer thread, consent, key, blobs, project policies, purge, export, sessions); the napi `Journal` and the edit-path sources in `fin-node` (`commit_log.rs` classifies outcomes from typed results and the store's `WriteOutcome` note); `finisherd`'s `diagnostics.ts` (six `diagnostics.*` RPCs, the source per transport, a token bucket per source of 50/s with a burst of 200, the settings watch); `fin`'s `diag.rs` and `fin diagnostics`.
- **Measured cost** (release, Linux VM): the disabled gate 0.4–0.8 ns (budget ≤ 5 ns); `record` p99 1–2.6 µs (≤ 5 µs); writer 468–616k diagnostics entries/s (≥ 100k) and 350–397 MiB/s of content (≥ 20 MiB/s); `record_sync` against a stalled writer returns at its 250 ms / 1 s timeout; 482 B per diagnostics entry, 792 B with a 2-op intent. On the commit path (`commit_overhead`, 1k-item project, median paired difference against `off` in the same round): diagnostics +3.2–7.3 µs (+0.14–0.33 %; budget ≤ 2 % and ≤ 20 µs), training +5.1–10.6 µs (+0.23–0.47 %; ≤ 5 % and ≤ 50 µs).
- **Deviations from the design text:**
  - The writer is not woken by data (Decision 18). It parks until its flush timer, so an entry reaches disk within ~2 s; `export`, `status` and a consent change flush first. A wake on every `try_send` cost a commit 13 µs.
  - The age and size caps also delete while recording is off (deletion only).
  - Merge and recovery entries carry the first record's txId, `<requestTxId>-1` (keyed, since it is not a ULID), on every path; `fin`'s `cli.command` for a merge names the same id.
  - `consent.changed` is journaled only for a change while a server runs (`diagnostics.consent`, a hand edit the settings watch applies). A restart under a different consent (an env override added or removed) writes none: the new `rev` and the stamps of the entries show it.
  - `--as-upload training` keeps only entries stamped `training` and allowed by the consent in force now (Decision 31; D7 corrected `fin-node`, which had mapped it to every purpose). With training on, metadata kinds are stamped with both purposes, so the training view also carries the metadata recorded while training was on.
  - Rate-limited `diagnostics.record` calls answer `recorded: false` and are counted in the service, not the journal. An unknown kind is `EVENT_KIND_UNKNOWN`. A consent write that fails is `SETTINGS_WRITE_FAILED` (exit 5); a merged `privacy` section that breaks the journal's rules is `SETTINGS_INVALID`.
  - `fin diagnostics show` has no `--limit` (`export --limit n` lists the newest entries). `fin` records no `cli.command` for `diagnostics purge`, so `purge --all` leaves no key behind. `help`, `schema` and usage errors are recorded with `online: false` when a server is reachable.
- **End to end** (`pnpm e2e diagnostics`, `scripts/e2e/diagnostics.mjs`): off by env leaves no `events/`. By default diagnostics are on and training is `undecided`, with no content. One `cli.command` per `fin` run. Outcomes `accepted`, `rebased` (`rebasedOver`), `deduped` and `conflict`, the undo's links, and matching actors on `cli.command` and `log.commit`. Every committed `log.commit` txId resolves through `tx.get`; keyed ids are computed with the install key through the test-hooks `Journal.idRefForTest`. The leak grep covers the temp dir, `$HOME`, `$USER`, the host name, argument markers and unkeyed `blake3:`. A `never` project is purged and dropped, also by a second server following the folder. `fin` cannot opt in; `FIN_TRAINING=on` records an intent; a hand edit opts in and `consent training off` withdraws (two `consent.changed`), which empties the training upload view; `purge --all` leaves no key and no blobs.

---

## 22. Testing

| Layer | Approach |
|---|---|
| `fin-core` | property tests: apply∘invert, rebase consistency, undo with interleaved authors, after rebase and after cherry-pick, validation soundness; replayed through `fin-wasm` in Vitest |
| Storage | segment export/import round-trip; simulated sync conflicts (duplicate seq, conflict copies, stale leases); network-root polling; offline libraries; database rebuild from segments |
| Compositor / audio | golden frames native vs WASM; audio mixer null tests; A/V sync measurement |
| Alignment | permissively licensed human-labelled set; §27.4's window gate, with boundary-error metrics as CI trend |
| Protocol | contract tests on generated types against a real `finisherd` with fixtures |
| Agents | `fin` eval harness (Codex, Claude Code, built-in): success, calls, tokens, retries |
| Sandbox | escape tests per OS (writes to `.finisher/` and `assets/` must fail; asset hash tampering detected) |
| Plugins | `fin-plugin-test`; conformance suites; registry TUF verification tests |
| UI | Vitest; Playwright visual QA against a fixture server |
| Performance | §17 budgets as CI gates |

---

## 23. CI (GitHub Actions)

- Actions pinned to commit SHAs.
- Matrix: macOS arm64 (no Intel Macs), Windows x64, Linux x64 (arm64 where available).
- **Gates:** build, tests, licence gate, cloud import-graph guard, file-size lint, generated-types drift, event-loop lint, performance and A/V budgets, sandbox escape tests, command-registry drift, registry-index drift.
  - Registry-index drift (2026-11-23, #230): `scripts/check-registries.mjs` regenerates every registry index and mirror into a temp copy, index stage then mirror stage, and fails on any difference (`REGISTRIES_DRIFT`).
  - Design (2026-11-23, #230): generated files are regenerated, never merged by hand; `pnpm regen` runs every generator in order (source indexes, exporters, mirrors, then a fixpoint check), and `pnpm regen --merge` does so inside a conflicted merge and stages the generated set.
- **Artifacts:** napi prebuilds (or the sidecar fallback), WASM build, signed and notarised release artifacts.

---

## 24. Sub-projects and build order

| # | Sub-project | Outcome |
|---|---|---|
| 0 | Bootstrap | Monorepo (Cargo + pnpm), MIT, `THIRD_PARTY_NOTICES`, CI skeleton, `AGENTS.md`, initial skills |
| 1 | **Spike (throwaway)** | Measure and decide (see below) |
| 2 | Minimal core + server | `fin-core` with **three ops** (insert clip, trim, delete) + `fin-store` + minimal gateway and snapshot/op stream + `fin` with those commands |
| 3 | **Walking skeleton** | `fin` edit → live in a bare web client → proxy preview with audio, end to end, on a project stored in a synced folder |
| 4 | Core breadth | Full op set, eval, layout, branches, undo, schema/type generation, property tests, segment export, lease, maintenance |
| 5 | Control plane breadth | Pairing/auth/environments, scopes, review workflow, jobs, library indexer |
| 6 | Media engine | Codecs, proxies, compositor, `fin-audio`, captions, Lottie templates, SVG, masks, colour/VFR, export |
| 7 | Agent runtime | Codex adapter (bundled), Claude Code CLI adapter, built-in agent, sessions/branches, subagents, roles, modes, OS sandbox, hooks, workspace artifacts, full `fin`, eval harness |
| 8 | Plugins + registry | Host, manifest, SDKs, local-folder registries (git ones are folders) with TUF verification, bundled analyzers (transcription + alignment, scenes, search, reframe, audio), generation providers, codec-backend and matte interfaces |
| 9 | Frontend + Electron | Editor, libraries UI, timeline, transcript view, branch bar, conversation, review mode; macOS/Windows/Linux packaging |
| 10 | Reviewer + skills | QA gate, critic, markers, share page; Uncut skills/rubrics ported |
| 11 | v1 features + hardening | Clip finder, reframe, caption templates, Lottie template packs, onboarding, signing/notarisation, release |
| 12 | After v1 | Public registry, raw Lottie, background-removal plugin, mobile, `finisher-cloud`, copyleft plugin repo |

**Plugin batches of the first-class plugins spec** (its §8.1; owner decisions 2026-11-18 and 2026-11-28). They sit inside sub-project 8, beside 8C–8H, and none makes 8C–8H wait:

| Batch | Outcome | Can start |
|---|---|---|
| P0 Parity gates and dogfood packs | P0a: the fork, deletion and "no private door" gates and the generated catalogue with its drift gate. P0b: `@finisher/agents` (roles, saved prompt, skills) and `@finisher/formats` replace host files | P0a now; P0b after 8J's consumers |
| 8I Customisation | layers and the resolver, settings, profiles, per-project enablement, the `local` source, `customise.*` | now |
| 8J Agent content | security items first (per-project crash loops, the install tick for unasked agent calls, scrubbed and spilled `data`, `default.plugin-egress`, the critic by declaration, hook-context replay); then roles, prompts and skills from packs | now |
| 8K Headless UI | declarative half (the `ui.*` vocabulary, handles, tools, editors' schema, cards, `ui.reveal`, the console renderer); panel half after spike S-UI1 (#244) passes | declarative half after 8I |
| 8L Workflows and file commands | file commands (v1), then workflows (after v1) | file commands after 8C and 8G; workflows also after 8K (menus) |

**Mobile (owner decisions 2026-11-08):** native iOS/Android with limited offline editing becomes sub-project 12, "mobile core and offline editing" (not designed yet); see `docs/specs/2026-11-08-mobile-offline-editing-decisions.md`.

**Spike (#1) measures**
1. napi apply/rebase on a 10k-item project with 1k-op branches. **Electron ABI prebuild** on all three OSes; if it's problematic, evaluate the sidecar fallback.
2. Render-plan size, against D24's "would change my mind" conditions.
3. WebCodecs → WebGPU → WASM preview at 1080p60 with **audio as master clock**. Measure A/V drift and whether `VideoFrame` ingest into wgpu is zero-copy or one copy.
4. **WebGPU and WebCodecs hardware decode in Electron on Linux** (flags, GPU blocklists). Map the fallbacks.
5. OS decode/encode on three OSes, including **HEVC on Windows** and **VA-API on Linux**, and short-GOP proxy encode speed.
6. **Word-alignment accuracy:** whisper.cpp alone vs a CTC forced aligner vs Parakeet-TDT, on a labelled set.
7. **Agent CLI control:** Claude Code stream-JSON permission requests, interrupt and resume; bundled Codex app-server with the vendored T3 client, run inside the OS sandbox.
8. **OS sandbox feasibility:** Seatbelt, Landlock and Windows AppContainer around a provider CLI.
9. **Signed and notarised throwaway build** (macOS + Windows) bundling Electron + Node server + napi `.node` + Rust workers + ONNX Runtime + the Codex binary.
10. **SMB/NFS and synced-folder behaviour:** segment export/import, lease heartbeat, conflict-copy detection on Dropbox/iCloud/OneDrive, polling cost on a large NAS library.
11. **thorvg in WASM** for Lottie template preview: frame time for typical templates at 1080p, plus parity with the native worker. Lottie templates ship in v1, so this applies even though raw Lottie is deferred.

**Spikes required before sub-project 9's design** (owner decision 2026-11-18, Gitea #197, with D10 and D35):
- (a) Hardware H.264 decode through WebCodecs with the open-codecs ffmpeg on macOS, Windows 11 and Linux.
- (b) S-UI1 panel confinement on the pinned Electron (first-class plugins spec §5.8). **Result (2026-11-28, Gitea #244): pass on Electron 45.2.3 (Chromium 156), macOS 27 (Apple M4; Windows 11 and Linux not run), in one tested shape, with DNS prefetch closed only by the app-wide resolver rules; the web client is not passed.** The pass covers the properties that passed (requests, navigation, WebRTC, DNS prefetch, process isolation, focus and reserved chords); drops did not, since OS drops, files included, reach a panel's view while the host must deliver ids only (plugins spec §5.9). **Release gate:** panels ship as `preview` only once the shell's native-drop interception is in, with its test that a panel cannot read a dropped file's contents. The tested shape gives each panel instance its own `WebContentsView` and in-memory partition. Its stops are a per-partition request filter allowing only the panel's package (the primary stop, for request-backed traffic), a required navigation guard, `will-frame-navigate` with the frame document's `frame-src` (`data:` and `blob:` navigations make no request and bypass the filter), a black-hole proxy with `disable_non_proxied_udp` for WebRTC (TURN over TCP leaked without the proxy), and denying permission handlers. The panel sits in a sandboxed iframe inside a host-owned frame document whose `frame-src` refuses self-navigation. A panel's frame gets a renderer process separate from the host's. In a shared session, panels of one package share one process; views with their own partitions never share. A panel costs 34 MiB idle and 41 MiB with a typical page in phys_footprint (panel process plus frame-document process). No limit was hit up to 1.5 GiB and Electron has no per-view cap, so the shell's watchdog enforces any budget (values open). **Decided (2026-11-28, Fable design judgement at the owner's request; Gitea #244):** the shape is one `WebContentsView` and in-memory partition per panel; DNS prefetch is closed by app-wide `host-resolver-rules` `MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE ::1, EXCLUDE localhost` (loopback only; Gitea #833), with remote servers reached through main-process Node or `finisherd`, whose lookups were checked to still resolve. Measured: without an `EXCLUDE` the rule also refuses the host page's loopback connection to `finisherd`; with exactly that rule a panel's `dns-prefetch` made 0 system lookups while the host page reached `finisherd` over `127.0.0.1`, `[::1]` and `localhost` (fetch and WebSocket) and a public name stayed refused. The desktop shell (sub-project 9) commits that case as a test on each desktop OS (plugins spec §5.8, acceptance); names other than loopback go outside Chromium's resolver (plugins spec §5.11 item 14). The host session (the shell's own pages) gets a request filter of its own that admits only the app's scheme and the connected `finisherd`'s origin, and a remote `finisherd` reached by name is resolved in the main process and connected by IP literal with the pinned key, or tunnelled through main (judgement P8, 2026-11-28; plugins spec §5.8 item 5). Panels are desktop-only by capability, so the web client gets none; **open (owner):** whether it ever admits panels (`panelEgress` or desktop-only, plugins spec Q7). The per-panel and per-window budgets' values stay open (owner); the per-OS memory metric is macOS `ri_phys_footprint` (measured), Linux `RssAnon + RssShmem` and Windows' private commit, `PrivateUsage` (specified). With synthetic input, Tab order did not cross views, so the shell carries it. Overlap of host popups over a view needs a host overlay view or hiding the panel's view. ***Measured on an unlocked session (2026-11-28, real `CGEvent` input):* the host takes focus back from a focused panel view and the panel cannot keep it; reserved chords never reach the panel; Tab never crosses views; host DOM draws under a view, and a host overlay view, hiding or shrinking the panel works around it; a host drag passing over a panel exposes the drag's types to it; a drop onto a panel's area, a Finder file included, goes to the panel, so the shell must keep drops away from panel views (no engine switch found); the AX tree holds the panel's content in place after the host's. **Owed:** Windows 11 and Linux runs; the shell-side block keeping drops away from panel views, with a test that a panel cannot read a dropped file's contents (the release gate above); the drag ghost; VoiceOver itself; drags out of a panel view; session growth under open and close churn. Residuals: in the web client, WebRTC and DNS prefetch cannot be closed by a page, process isolation was not measured, and only navigation was tested, in Electron's Chromium 156 (Firefox, Safari and a stand-alone Chrome not run); the web client's WebRTC and DNS egress is inferred from the Electron runs. Egress was observed with listeners, a Chromium net log and socket sampling, not packet capture. The details and numbers are in the plugins spec, §5.8.
- (c) The standalone signed Node bundle with the `runAsNode` fuse off.
  - **Result, macOS (2026-11-28, #245; Apple M4, macOS 27, Electron 45.2.3, signed ad hoc with the hardened runtime by owner decision):** works. **Node LTS: 26.13.1 "Lithium"** (official darwin-arm64 build, its SHASUMS256 checked; Node 26's first LTS release, 2026-11-10, a security release). Node 24 "Krypton" is in maintenance and Node 26 is what Electron 46 embeds, so the repository targets Node 26 LTS. Electron 45.2.3's own Node is 24.22.2.
  - **Layout:** `Resources/server/bin/node`, and `Resources/server/app/` holding finisherd's production tree (`pnpm deploy --prod`, so the lockfile's versions) laid out like the repository: `@finisher/contracts` and `core-types` sit outside `node_modules` (Node strips types only outside `node_modules`), and fin-node's `.node`, `fin-workers` and `fin-sandbox-exec` stay in its package. The shell starts finisherd as `<server>/bin/node <app>/apps/finisherd/src/main.ts serve --server-data <dir>` with an allow-listed environment.
  - **Fuse:** `@electron/fuses` reads `RunAsNode is Disabled`. `ELECTRON_RUN_AS_NODE=1 <app> -p …` then starts the shell's own main and never evaluates the script (the fuse-on copy prints Node's answer), and the old run-as-node start of finisherd from the fused app never comes up.
  - **Signing:** every Mach-O is signed inside out, `codesign -s - --options runtime`; `codesign --verify --strict --deep` passes, `-dv` shows `flags=0x10002(adhoc,runtime)`, and `spctl -a -t exec` says `rejected` (ad hoc, not notarised; expected). **Entitlements Node needs:** `allow-jit` (without it V8 aborts at start; `--jitless` runs). `disable-library-validation` is needed only because ad hoc code has no Team ID: without it Node cannot `dlopen` fin-node's `.node`, and Electron cannot load its own framework. With one Developer ID team for every binary it should be dropped (unverified). The Electron app and helpers took `allow-jit` and `allow-unsigned-executable-memory`.
  - **Loads from the bundle:** fin-node's `.node` is mapped from the bundle (`vmmap`), finisherd starts `fin-workers watchdog` and `fin-workers media` from it, and `fin-sandbox-exec` runs under the hardened runtime.
  - **Console principal and self-pairing from Electron's main process** (not the child's environment): the main process reads `auth/console.key` and proves as `console` (`human: true`, owner subject) with finisherd's own `auth/crypto.ts` and `console/ndjson.ts`, which import no fin-node and load through Electron's type stripping. Then `auth.pair.offer {self: true}`, `/pair/redeem` over loopback, `/pair/status` with DPoP answering `approved` at once, `/auth/token`, `/auth/ws-ticket` and the WebSocket open all work, under both ways of starting finisherd.
  - **Cold start** (spawn until `finisherd.json` and the first `server.hello` answer, a fresh server data each time, the two ways alternating, 32 runs each; the host was at load 3–8 from other work): bundled Node 26.13.1 p50 867 ms, p90 1,258 ms (min 763 ms); Electron run-as-node p50 847 ms, p90 1,171 ms (min 731 ms). The difference is within noise on a loaded host. finisherd's own start dominates: the runtime alone (`-e 0`, 40 runs) takes p50 28 ms on Node versus 55 ms on Electron as Node. The first run of a freshly copied bundle took 1,556 ms bundled and 1,198 ms run-as-node, then the warm range. These are warm-cache numbers: `purge` needs sudo, which the spike did not have.
  - **Size:** the Node binary adds 139.7 MiB (app on disk 602 MiB vs 463 MiB; zipped 217.4 MiB vs 175.4 MiB). The rest of the server is fin-node's `.node` 46.0 MiB, `fin-workers` 29.7 MiB, and the `effect` and `openai` packages.
  - **A partial suite run:** on Node 26.13.1, finisherd's pairing, DPoP, control-store (`node:sqlite`) and HTTP-front suites pass, 65 of 65. The full suite belongs to the Node 26 move.
  - **Still owed:** Developer ID signing and notarisation (no signing account chosen yet), with library validation left on; Windows and Linux; cold-cache numbers; a media job run end to end from the signed bundle under the hardened runtime. **In the spike's view (not decided), none of these gates sub-project 9's design; they gate release.**
  - **Done: the move to Node 26 LTS** (owner decision 2026-11-28, #245). `.node-version` pins 26.13.1 exactly, and CI's `setup-node` steps read it; the root `package.json` and the server packages (`finisherd`, `fin-node`, `eval`) take `engines` `>=26.13.1 <27`. The packages Electron loads (`preview`, and the `contracts` and `core-types` it imports) keep `>=24.22`, as do `plugin-sdk` and plugin manifests. Electron's main process also loads three of finisherd's own files for the console principal and self-pairing (above): `apps/finisherd/src/auth/crypto.ts`, `apps/finisherd/src/console/ndjson.ts` and the `console/pipe-client.ts` it imports, which on Windows loads fin-node's napi binding. Those files and fin-node's napi load use only APIs present in Node 24.22 as well as Node 26; each says so in its header. A `node` plugin runs on finisherd's Node 26, whose permission model refuses sockets (`ERR_ACCESS_DENIED` on `net.connect` and `listen`); under Node 24 it did not (sub-project 8 §3.2). `third_party/preview-tools.json`'s `electron.node` stays 24.22.2: it records what Electron 45.2.3 embeds, and Electron stays 45.2.3. The full finisherd suite ran on Node 26.13.1 for the move.
- (d) WebGPU coverage on a real Linux desktop (AMD, X11).

**Client contract gates before sub-project 9** (owner decision 2026-11-19, D49): 6F lands first, then a headless run of the real client path (connect, open, subscribe, edit, preview frame) and a skew test with a client one schema version behind the server. Both are gates. Design: the harness for both, in the plan that precedes sub-project 9. Design (2026-11-23, #317): the N−1 client is a build of a pinned commit (`third_party/skew-client.json`); a gate fails a model bump that does not move the pin. Built (2026-11-27, #317): both runs are gates. `client-path.spec.ts` and `skew.spec.ts` run in headless Chromium and both Electron shells (the default build and the open-codecs one) in the `client-gates` job of `.github/workflows/preview.yml`, on every push to the integration branch and every pull request, with `FIN_REQUIRE_BROWSER=1` and `FIN_REQUIRE_BROWSER_GPU=1`; `scripts/check-client-gates.mjs --report` fails the job unless every step of `gate-steps.json` and every row S1–S4 ran and passed in each shell with no result skipped, and its static half (`pnpm gates`) fails a spec file that is missing, skips (`test.skip`, `test.fixme`, `.only`) or lacks a step or a row, or a tree with no job that runs both specs so. *6F landed 2026-12-03* (#810 closed 029df502c; #813 T27 closed); Task 26, the Linux real desktop (#812), stays owed per the owner (2026-11-28).

**U2 stage 1** (Batch U part 2, sub-project 4 §4.9.6) carries D40's asset identity and location and the persisted-format parts of D47 (the mask list, generator items) where they fit its bump (v9; model v8 lands first as planned). D55's traits land in U2 stages 2–3; D54 is built by 7G.

---

## 25. Salvage from legacy `video-creater`

Ported deliberately:
- Atomic save, journal and recovery ideas (`project/storage.rs`, `project/split.rs`) → `fin-store` segments and maintenance.
- Process runner (`render_pipeline/process.rs`).
- Keychain credentials (`provider_credentials.rs`).
- Licence-policy gate (`render_pipeline/plugin_policy.rs`, policy scripts).
- Pinned model downloads (`speech_models.rs`).
- Signed generation catalog and paid-call recovery (`generation/`).
- `dnd-timeline` usage and timeline helpers (`src/lib/timeline-*`).
- Compositor starting points (`frame_compositor/`, `gpu_graphics/`, `graphics/`).
- thorvg vendoring and provenance (`vendor/dotlottie-rs/SOURCE.json`).
- Matte reference (`project/matte.rs`).
- Visual QA approach.
- Legacy skills where Uncut's don't cover a need.

**Not carried over:** Temporal, GStreamer/GES, Tauri, Swift sidecars as core dependencies (an optional macOS acceleration plugin is allowed), the split JSON project format, hand-maintained IPC types, the 182-arm tool dispatcher.

---

## 26. Risks and open questions

| Risk | Mitigation |
|---|---|
| napi + Electron prebuild matrix unproven | Spike #1.1; sidecar fallback with the same API |
| WebGPU/WebCodecs gaps (Linux Electron, older GPUs, iOS later) | Spike #1.3–4; server-rendered preview fallback |
| Word-timestamp quality | Forced-alignment stage; metric + fixtures; spike #1.6 |
| Agent CLI protocol drift | Bundled Codex pinned to the vendored client; Claude Code version detection; adapter boundary; eval harness |
| Windows sandbox feasibility | Spike #1.8; hash-verified assets as an integrity backstop |
| Windows HEVC / Linux codec gaps | Capability report, guidance, codec-backend plugins |
| Sync services mangling project folders | Immutable segments, lease, conflict-copy detection, rebuild from segments; spike #1.10 |
| `fin-core` god-crate | Module per op; file-size lint |
| Upstream T3/Uncut churn | Frozen vendored slices |
| Scope | v1 cuts (§1); skeleton at #3 |

**Open questions**
1. Codec patent posture review with counsel before commercial launch (Gitea issue #91, "Counsel before release/upload").
2. Per-language aligner and model choices, decided after spike #1.6 and licence checks.
3. Lease heartbeat interval and polling cadence defaults, tuned after spike #1.10.

**Product and business questions (not blocking the architecture)**
4. Trademark and domain clearance for "Finisher" before the name goes public.
5. GitHub: owning account or org, public-from-day-one vs private until v1, and when the legacy `video-creater` repo name is replaced.
6. Contribution policy: DCO sign-off (recommended) vs CLA.
7. Windows code signing: procure Azure Trusted Signing or an EV certificate. Apple Developer ID exists.
8. ~~Which generation-provider plugins ship first-party in v1.~~ Decided 2026-11-07: OpenRouter and fal.ai (§14.3).
9. Authoring and licensing of the starter Lottie template packs and caption presets.
10. Rights-cleared test footage for the eval harness, alignment fixtures and golden frames.
11. Direct publishing to TikTok, YouTube, Instagram (proposed: after v1).
12. Pricing and paid hosted feature set (cloud phase).

---

## 27. Post-spike amendments (revision 3)

Spike code, evidence and the report were throwaway and are not kept in the repository; this section is the durable record. Where an entry conflicts with an earlier section, the entry wins.

1. **§7 Rust/TS boundary (S1, S2): confirmed.**
   - napi measured: apply p99 1.9 µs, same-track 1k-op rebase 4.0 ms (every op shifted), event-loop p99 1.35 ms.
   - A TS model rebases about 5.8× slower at p50 (22.9 ms, JSON parsing excluded) and uses 2.4× the memory.
   - Baked render plans are small (676 B/frame), but keyframe evaluation and caption layout still have to be shared Rust code.
   - The sidecar fallback is measured at 22 µs p99 and is the documented alternative if napi prebuilds fail on any platform.
   - **Linux x64** (Ubuntu 24.04 VM, Alder Lake):
     - apply p99 3.4 µs, rebase 5.3 ms, event loop 1.1 ms, sidecar 32 µs;
     - Electron main and `ELECTRON_RUN_AS_NODE` child load 5/5, with state hashes identical to macOS.
   - **Windows 11 x64** (Ryzen 7 7800X3D, MSVC):
     - apply p99 2.5 µs, rebase 5.2 ms, sidecar 31 µs over a named pipe;
     - Electron main and child load 5/5, with identical state hashes.
     - Windows timers tick at 15.6 ms, so event-loop latency needs a longer measurement window there.
2. **§12.3 preview (S3):**
   - Frame ingest is `copyExternalImageToTexture` (one GPU copy, 0.4 ms p95).
   - The preview scheduler must be **cadence-aware**: it measures the real display/rAF interval and paces against it.
   - **End-to-end A/V latency (S3b, measured by ScreenCaptureKit capture; offset = sound − light, + = audio late):**
     - The round-1 scheduler plays audio **37 ms early** on average (−48 ms under load), because frames reach the glass 23–56 ms after rAF, with a pipeline depth that varies per run. `getOutputTimestamp` already includes CoreAudio output latency.
     - The player therefore samples the audio clock at rAF + the running median (last 9 probes) of Element Timing `presentationTime − rAF` + scan-out + panel response, and shows the **nearest** frame. The probe is a 1-px `elementtiming` element inserted every 30 rAFs. Panel response is 5 ms until physically verified.
     - It never adds `outputLatency` (double-counting). Result: compensated |offset| p95 7.4 ms (held out).
     - **The display-correction constant is per platform and measured, never assumed.**
       - Element Timing `presentationTime` is 1.75 ms after the real display time on macOS but 4.8 ms before it on Windows.
       - The "nearest frame" window is half the **display** refresh interval, not half the content frame.
     - **Windows (RX 9070 XT, 144 Hz, measured with Windows.Graphics.Capture + WASAPI loopback):**
       - Uncompensated |offset| p95 13.9 ms: frames reach the glass a steady 2 refreshes after rAF.
       - Compensated p95 9.1 ms (held out).
       - `getOutputTimestamp` already includes the WASAPI output latency there too (−0.97 ms vs the OS play time).
     - The player interpolates the audio clock between render callbacks (Windows steps it every 10 ms).
     - Open: physical panel check (240 fps phone test), Bluetooth/AirPlay outputs, refresh rates other than 60 and 144 Hz, Linux. About 2 % of macOS events have a one-refresh window-server slip.
   - Drop bursts under machine contention came from the compositor cadence falling to about 53 Hz, not from the pipeline.
   - **Linux, Intel Gen12 iGPU (S3/S4, Docker on Xvfb, so indicative):**
     - WebGPU runs on Vulkan/ANV, not the fallback adapter.
     - WebCodecs decodes H.264, HEVC (incl. Main10), VP9 and AV1 on VA-API: 889–1,875 fps at 1080p, with the video engine verified busy.
     - The wgpu preview ran 1080p60 with 59.99 fps, 0 drops, ingest 0.3 ms, scrub p95 7.3 ms.
   - **Chromium switches on Linux:**
     - Wayland: none, because Vulkan switches crash the GPU process there.
     - X11 without DRI3: `--use-angle=vulkan --enable-features=Vulkan,VulkanFromANGLE,DefaultANGLEVulkan`.
     - `--ozone-platform=headless` is unusable.
   - **HEVC on Linux:** Chromium has no software HEVC decoder there, so HEVC preview needs VA-API or a proxy.
   - **Without a GPU:** only the SwiftShader/llvmpipe fallback is available, behind unsafe flags. Such machines use proxies and server-rendered preview (D31).
   - A real-desktop Linux run with real vsync is still pending: owed until a physical Linux desktop with a hardware GPU exists (owner decision, 2026-11-28; spec 6 §29.5, #812).
   - **Windows (RX 9070 XT, 4K 144 Hz HDR desktop): confirmed.**
     - WebGPU runs on D3D12, not the fallback adapter; ANGLE and the compositor run on D3D11; `importExternalTexture` works.
     - The 1080p60 preview ran at 59.96 fps with 0.06 % drops, ingest 0.2 ms and scrub p95 27 ms.
     - WebCodecs hardware decode at 1080p: H.264, HEVC Main/Main10, VP9 and AV1 at 969–1,206 fps. No software HEVC decoder.
     - WebCodecs hardware H.264/HEVC **encode hangs** (supported, but no chunks). Encode stays in `fin-codecs`, not WebCodecs.
     - Chromium on Windows ignores `powerPreference`: GPU choice on hybrid machines follows the Windows per-app graphics setting.
3. **§12.1–12.2 codecs (S5):**
   - Rust/objc2 AVFoundation and VideoToolbox are confirmed: 2.5k fps 1080p decode, HEVC Main10 HLG, 24× realtime short-GOP proxies.
   - The hardware decoder path is verified in use via a VideoToolbox session. 
   - **Software fallback encoder (S5b): SVT-AV1** (preset 10, CRF mode, closed GOP every 15 frames). On an M4 it ran 9–22× realtime at 540p, both with all cores and with 4 threads. It was +1.2 to +1.5 dB PSNR over rav1e at matched bitrate, with a 69 ms p95 software scrub. It adds 3.8 MB.
   - **rav1e is dropped** (0.4–1.3× realtime; doesn't scale with threads at 540p).
   - **libvpx VP9 `--rt`** (cpu-used 6–7) is the reserve for clients without AV1 decode.
   - **Licence:** SVT-AV1 is BSD-3-Clause-Clear + AOMedia Patent License 1.0, the same patent licence as dav1d and libaom. It is added to the cargo-deny allow list and `THIRD_PARTY_NOTICES` when adopted.
   - **Build:** from source at a pinned, vendored tag; never the binding's prebuilt download. Keep a minimal FFI as the fallback to the single-vendor binding.
   - **Linux x64 (Alder Lake, AVX2):** builds from source; 10.4× realtime all cores and 10.7× on 4 threads at 540p; PSNR matches arm64 within 0.02 dB; static lib 10.5 MB.
   - **Windows x64 (MSVC + NASM, Ninja):** builds from source; 17.2× realtime all cores and 16.0× on 4 threads; quality identical to Linux; static lib 12 MB.
   - **Windows Media Foundation (Rust, RX 9070 XT):**
     - hardware decode verified (D3D11 textures, video engine busy): H.264 1080p 1,119 fps, HEVC Main10 HLG 1,114 fps;
     - 540p short-GOP proxies via the AMD H.264 MFT at 18.1× realtime, keyframes exactly every 0.5 s.
     - `fin-codecs` binds the hardware encoder MFT explicitly by adapter: the default sink writer picked the iGPU's MFT and hung.
     - Media Foundation ignores MP4 edit lists, so our demuxer applies them (VFR → CFR is then exact).
     - **HEVC needs the HEVC Video Extensions**, the only HEVC decoder Media Foundation offers. Without them Finisher decodes HEVC through D3D11VA directly, as Chromium does. Not yet verified on a machine without them.
   - **Linux VA-API (Intel Gen12):**
     - decodes H.264, HEVC Main/Main10, VP9 and AV1;
     - encodes H.264, HEVC and VP9 (low-power VDEnc), with 540p proxies at 26.7× realtime; no AV1 encode.
     - `fin-codecs` on Linux uses libva FFI (MIT; `cros-libva` BSD-3 is an alternative) and keeps frames on the GPU: 10-bit download to the CPU is slow (174 fps).
4. **§13 transcription and alignment (S6):** the default English pipeline is:
   - **Parakeet-TDT 0.6B v2** (CC-BY-4.0, attribution) for the transcript;
   - **wav2vec2-base-960h** (Apache-2.0, fp32 ONNX; int8 costs 7–10 ms of p95) CTC Viterbi word spans;
   - a **learned start/end boundary correction** (S6b): gradient-boosted trees, 0.5 MB, ported to Rust. Features are CTC blank probabilities, band energies, energy edges and pause/letter context. It is trained on MFA-aligned LibriSpeech dev-clean, speaker-disjoint from test.
   - **Measured, held out (WER 1.9 / 4.1%; RTF ≈ 0.1 on CPU):**
     - start/end p95 vs MFA references: 46/49 ms on test-clean and 52/60 ms on test-other (round 1: 80/119 ms).
   - **Quality gate** (replaces "p95 ≤ 50 ms"):
     - ≥ 95 % of word starts and ends must fall within [−125, +45] ms of human-labelled boundaries (ITU-R BT.1359 detectability: a caption late by more than 45 ms, or early by more than 125 ms).
     - p95 against MFA ≤ 50 ms is tracked, not gated.
     - p95 ≤ 50 ms against humans can't be a gate: published evaluations put only 89 % of MFA's word boundaries within 50 ms of hand labels (Rousso et al., Interspeech 2024).
     - On MFA references (held out), 95.9 % of starts and 96.9 % of ends are in the window.
     - **Reference set (S6c–S6e):** the owner's reel (187 words) plus 12 ElevenLabs clips (en, uk, de, es, fr, pt-BR; 1,450 words). The owner checked English and Ukrainian word by word and corrected what was wrong; unchanged edges there are confirmed correct. The other four languages are unverified references (mostly the generator's own timing). Labels came from an independent prefill, never from the pipeline under test. ElevenLabs audio is evaluation-only: never used to train or tune. **Retired 2026-11-07** (sub-project 8 decision 6): the generated clips leave the evaluation set; permissive human speech is relabelled in their place, the owner's footage stays evaluation-only under a written licence, and MUSAN is filtered per file (PD/CC0/CC-BY).
     - **English, measured vs those labels:** the pipeline above puts 95.7 % of starts but only 75.7 % of ends in the window (reel 89.8 / 70.6). Every miss is late: the boundary correction, trained on MFA conventions, extends ends about 60 ms past where people place them.
     - **Decision:** starts use the learned correction; **ends use the raw CTC span end** (95.7 / 91.5 % pooled, 89.8 / 83.4 % on the reel). This was chosen on a small set from about 40 candidates (listed in the archive), so expect some selection optimism.
     - **Next step (sub-project 8):** retrain the boundary correction on permissive public data with the gate window as its objective, with music mixed in (the reel's misses are under background music). Fitted end offsets reached 96.8 % in leave-one-clip-out, which shows the headroom.
     - Rejected on these labels: Parakeet's native timestamps, whisper cross-attention timing, NeMo Forced Aligner (80 ms frames), larger CTC models (no gain beyond noise at 3–5× the cost), VAD/energy edge snapping and speech enhancement before alignment. CrisperWhisper (NC weights) and whisper-timestamped (AGPL) are excluded on licence.
     - Digit words ("6", "$20", "7:30") get no timing from CTC; numbers are spelled out per language before alignment. Ukrainian needs grammatical case agreement (a permissive verbaliser is still to build).
   - whisper.cpp alone is not acceptable for per-word captions. Qwen3-ForcedAligner was evaluated and rejected: 80 ms timestamp steps.
   - **Multilingual (uk, de, es, fr, pt-BR): one shared stack, no per-language models.**
     - Transcript: whisper large-v3-turbo (MIT) with the language forced: 2.3–3.5 % WER on every language. Parakeet v3 is rejected for non-English: it can't force the language and switched to English mid-clip in French (30 % WER).
     - Alignment: the same wav2vec2-base-960h CTC, with accents stripped and Cyrillic transliterated. It beat every permissive per-language XLS-R model and a phoneme CTC model in every language.
     - Learned start correction, raw CTC ends (as in English): starts 98–100 % and ends 94–98 % in the window against the references; Ukrainian and French ends miss the 95 % line by about 1 point, all at pauses.
     - Runs on CPU via ONNX Runtime at about 0.14 real-time factor with whisper turbo. GPU is not needed (DirectML was 3–4× slower than CPU on an RX 9070 XT).
   - MMS models are excluded (CC-BY-NC).
5. **§8.2 providers (S7):**
   - Claude Code is launched with `-p --input-format stream-json --output-format stream-json --verbose --permission-prompt-tool stdio --setting-sources project`. `--permission-prompts host` alone auto-denies.
   - Codex is driven over newline-delimited JSON-RPC (`initialize`, `initialized`, `thread/start`, `turn/start`, `*/requestApproval` → `accept|decline`, `turn/interrupt`, `thread/resume`).
   - Adapters bind events and errors to the emitting process, ignore late messages from a replaced process, and fail the pending turn on spawn failure or exit.
6. **§8.4 sandbox (S8):**
   - Protected roots (`.finisher/`, `assets/`) deny **both file-write and file-link**; this closes hardlink escapes.
   - Writable roots: `workspace/`, temp dirs, and each provider's own state dirs (`CLAUDE_CONFIG_DIR`/`~/.claude`, `~/.codex`, caches).
   - The sandbox, not the approval policy, is the guarantee: with a fooled allow-all policy only the sandbox blocked writes.
   - **Linux Landlock (ABI 4, kernel 6.8): confirmed.** 90/90 escapes blocked; unsandboxed, 7/7 succeeded.
     - Landlock only adds access, so a protected root can't sit inside a writable root. Write roots are enumerated around protected roots.
     - Each agent gets a private `TMPDIR` inside a write root instead of `/tmp`.
     - A hardlink denial surfaces as EXDEV. TCP can be filtered; UDP can't.
     - Real agent turns under Landlock still need logged-in CLIs on a Linux host.
   - **Windows AppContainer (normal, not LPAC): confirmed.** 90/90 core escapes blocked, plus Windows-specific paths. Those are junctions, ADS, 8.3 names, `\\?\` paths, admin shares, WMI and `schtasks`; all succeed unsandboxed.
     - LPAC is rejected: it breaks node, curl, git, PowerShell, ConPTY and Codex.
     - **Allow-only ACLs.** Deny ACEs and integrity labels don't stop an AppContainer (17/25 and 9/25 escapes). Protected roots sit outside write roots. If nesting is unavoidable, the protected root stops inheriting, and the parent loses delete-child.
     - **One container profile per project** (`finisher-<project-uuid>`, never reused), granted once. Launch takes 35 ms against 3.1 s when granting and revoking per launch on 10k files.
     - **ACL changes go through one broker in `finisherd`**, with a write-ahead log and a startup sweep. Concurrent read-modify-write lost a grant, and a crash leaves ACEs behind (5/5).
     - **Per session:** a private TEMP/home, a private window station and desktop (CLIs don't start without one), a kill-on-close job, and only the standard handles. `fin` talks to `finisherd` over a named pipe, because loopback TCP is blocked.
     - Imported assets are copied, not moved: a moved file keeps its old ACL.
     - **Open: Claude Code's Bash tool.** Git Bash/MSYS can't start in any AppContainer; PowerShell and cmd work. Decide before Windows ships: PowerShell-only, a non-MSYS shell, or a brokered shell tool. *Decided 2026-11-18 (owner, Q1(b)): Claude Code's own `Bash`, which needs Git Bash. Finisher's brokered shell is deleted (owner, 2026-11-18, Q-C). On Windows each CLI behaves as the plain CLI (owner, 2026-11-18, Q-W): Finisher puts no AppContainer around either CLI (one would stop Git Bash); Codex uses its own Windows sandbox; Claude Code's `Bash` runs unsandboxed, a stated residual, since no sandbox today runs Git Bash with strong isolation (sub-project 7 §8.6.3). Planned; built by sub-project 7D Task 20.*
     - **Open:** a non-elevated desktop user, and real agent turns.
     - A restricted token is not better: no network isolation, and it breaks DNS, ConPTY and PowerShell.
7. **§8.4 / §16 environment (S1, S7):** *every* child process (desktop shell → `finisherd` → workers, agents, plugins) starts from an explicit environment allow-list. Inherited `ELECTRON_RUN_AS_NODE` (the fuse is off, D35, but the variable is still stripped), `CLAUDECODE` and `CLAUDE_CODE_*` must never pass through.
8. **§23 packaging (S9):**
   - The signed bundle needs only `com.apple.security.cs.allow-jit`.
   - Release builds prune per-platform binaries (ONNX Runtime ships all platforms) and download optional components on demand; the spike bundle was 645 MB.
   - The shell build lists `node_modules` in `extraResources` explicitly, because electron-builder drops them silently.
   - **macOS: notarised.** Publisher is the owner's Apple Developer team.
     - The app is signed with that team's Developer ID Application certificate and notarised with an App Store Connect API key (`notarytool --key/--key-id/--issuer`, the same path CI will use).
     - Stapled; Gatekeeper reports "Notarized Developer ID"; all native parts launch.
     - Apple's queue took about 30 minutes, so release CI must not use a short notarisation timeout.
   - **Linux (Ubuntu 24.04):** AppImage 270 MB, deb 207 MB; napi, ONNX and Codex load.
     - Ubuntu's AppArmor user-namespace restriction disables the Chromium sandbox unless an AppArmor profile is installed. An AppImage can't install one and so runs with the sandbox silently off.
     - **Linux ships as deb/rpm with the AppArmor profile; the AppImage is secondary and warns.** AppImage also needs libfuse2.
   - **Windows:** a per-user NSIS installer, 220 MB (789 MB installed, of which Codex is 355 MB); napi, ONNX and Codex load.
     - electron-builder doesn't sign single-file `extraResources`. Native files ship inside directory entries so that every PE gets signed; the release check runs `signtool verify` on every PE (17/17).
9. **§6.7 storage (S10):**
   - **The round-1 check-then-write lease is rejected.** On SMB it split-brained:
     - 111/200 races from one Mac;
     - 6/50 from two machines on a fresh folder;
     - 50/50 with per-writer temp names.
   - **SMB 3.1.1, macOS + Linux clients: the fenced lease is required.**
     - **Claim:** epoch by exclusive create (`O_EXCL`), per-writer temp files, retried rename.
     - **Reads:** lease reads are uncached (`F_NOCACHE` on macOS, `O_DIRECT` on Linux). Default client caching held stale content for 14–36 s; uncached reads cut the worst lag to 60 ms.
     - **Takeover:** only after stale-after, plus a confirming re-read ≥ 1.5 s later.
     - **Fencing:** a check (no newer epoch claim) before every write and after every heartbeat; the holder self-fences at its stamp + 2×TTL. An unreadable lease (e.g. EACCES) counts as held.
     - **Results:** the hardened-but-unfenced design survived 200/200 cross-machine races but took over early in 12/24 kill -9 tests and let a stale holder clobber the new one in 10/10. The fenced design: 0/24 early takeovers and 0/20 stale writes.
   - **Defaults:**
     - SMB roots: TTL 10 s, heartbeat 5 s, stale after 30 s, lease polled every 2–5 s.
     - Local roots: TTL 5 s, heartbeat 5 s, stale after 15 s.
     - Durability uses plain `fsync`: `F_FULLFSYNC` is ENOTSUP on macOS smbfs.
     - Server ids are case-normalised (shares can be case-insensitive). `link()` is unavailable.
     - Warn on `cache=loose`, `actimeo` > 1 or SMB1.
   - **Clock skew: a lease never compares the local clock with server mtimes.** A Windows client 9.7 s ahead of the NAS split-brained the hardened lease in 105/105 races; with the clock corrected it passed 200/200.
     - Staleness is judged in server time: the server's clock offset is measured from the mtime of a freshly written probe file, or by heartbeat-counter progress.
     - Fencing still prevented every stale write under skew.
   - **Windows SMB client:**
     - `create_new`, hard links and no-replace rename each had exactly one winner in 100/100 races.
     - Rename-over fails with ACCESS_DENIED while a reader holds the file open, so lease readers open with delete sharing and writers retry.
     - Directory fsync isn't possible on Windows (ACCESS_DENIED), so it is a no-op there.
   - **Windows ↔ Mac on one share: the fenced lease above is not enough. The lease is revised as follows (spike "v3", the required design):**
     - **Why:** after a Mac rename-over of `lease.json`, Windows reports the file *missing* for up to 5 s (its file-not-found cache; `FILE_FLAG_NO_BUFFERING` doesn't help), so the fenced lease treated a live lease as absent: 5/12 early takeovers even with correct clocks, 3 of them of a live holder. A newly created claim file can stay invisible to Windows `stat`/readdir for up to 9.9 s. Under real clock skew (+9.9 s) the fenced lease took over early 12/12, and the 1.5 s confirm re-read missed a live holder at TTL 10 s.
     - **Record:** `lease.json` is created once, then always rewritten **in place** as a fixed 512-byte record with a checksum (never rename-over). In-place writes were visible to the other host before the writer's call returned. Reads stay uncached.
     - **Missing or unreadable:** a missing `lease.json` while any `lease.claim-*` exists counts as held, never absent. An unreadable or bad-checksum record counts as held when acquiring and as **lost** when fencing.
     - **Epoch:** the record's epoch is authoritative; claim-file existence is only a secondary signal (it can lag 10 s on Windows).
     - **Time:** staleness is judged in server time. The offset is measured from a freshly written probe file's mtime and re-measured periodically (a synced host still drifted about 29 ms/h). A takeover is refused when the probe's round trip exceeds TTL/4.
     - **Result (v3):** 300 cross-host races with 0 double holders, 0/48 early takeovers and 0/50 stale writes, under emulated +9.9 s skew and after the clock was corrected. The skew emulation reproduced the real-skew behaviour (4/4).
     - The defaults above hold (TTL 10 s, heartbeat 5 s, stale after 30 s, 1.5 s confirm, self-fence at stamp + 2×TTL). Overshoot was 1.45–3.3 s.
     - **Still to validate:** v3 with Linux clients, under network loss, with a real (not emulated) skew, and with segment writes in flight.
     - **Clocks:** Windows did eventually sync on its own, but only after running 9.9 s off for at least a day with "Set time automatically" on. The design assumes any client clock may be wrong by seconds and never asks users to fix it.
   - **Conflict detection stays mandatory.** A write already in flight during network loss landed 10 s after takeover. Segments carry their epoch; duplicate sequence numbers, lower epochs, sync conflict copies and unknown server ids put the project read-only and prompt recovery.
   - **Media on a NAS:** a 1080p H.264 reel decoded at 650–686 fps over SMB (about 66 MB/s; first frame 0.11–0.23 s) against about 2,300 fps locally, and proxy speed was similar. Proxies stay local.
   - **Library scans on a NAS:** about 60k files take 161 s with 32 parallel stats against 450 s serially. Full scans run on open or on demand, never continuously; network roots are polled by directory mtime every 60 s.
10. **§12.5 Lottie (S11):**
    - thorvg WASM is confirmed for template preview (≤ 2.9 ms per 1080p frame, 77.6 dB vs native).
    - The preview must size the Lottie render target from the intended pixel size, not the canvas bounding rect.
    - **Text slots (S11b): thorvg text is not used for slots.**
      - Slot text is laid out and rasterised by the shared Rust text engine (`fin-text`: cosmic-text + swash, the same path as captions). It is oversampled for animated scale and injected as an image slot.
      - The spike's `fin-text` rendered native and wasm32 bit-identically in 10/10 cases, with Arabic shaping, bidi, kerning and font fallback.
      - Its output is also byte-identical across x86-64 Linux and arm64 macOS (20/20), on condition that fonts are always bundled, never taken from the system. *Since 4C (item 15): always pinned bytes, fetched on demand, never taken from the system.*
      - Why not thorvg: it lacks shaping, bidi, kerning, colour emoji, per-glyph font fallback and OTF/CFF fonts. Its text layout also differs across versions, and a wrapped 7-line box took 12 ms per frame.
      - Per-character animators work only on baked-glyph templates.
      - **Colour emoji is open:** swash has no COLRv1, so this needs a bitmap or COLRv0 font, or a COLRv1 painter.
    - Native thorvg is pinned to the thorvg version inside the shipped dotlottie-web (v1.1.x). A golden-frame test checks it: v1.1.1 is pixel-identical to dotlottie-web 0.81.0, and the legacy 1.0.6-dev pin is not. *Superseded (6D Decision 28, 6F Task 18; item 33):* native thorvg is pinned to its newest release tag (v1.1.3), and the pair that ships is **measured and locked**: native thorvg v1.1.3 (`589bc412`) against dotlottie-web 0.82.1 (embedding thorvg `ce12cdd0`, v1.1.3 plus one audio-only commit) is **pixel-identical** (504 of 504 corpus frames byte-equal, compared in straight RGBA with the native frames un-premultiplied by thorvg's own rule, owner 2026-11-27), recorded in `third_party/lottie-pair.json` and held by `scripts/check-lottie-pair.mjs`, so neither side moves without a new T2 run (spec 6 §11.1, §13.2, §29.3).
    - Hosts validate that every font a template names is registered; unregistered names fall back differently per runtime.
    - Template JSON is validated, and export runs in the sandboxed worker, because thorvg segfaults on malformed `chars`.
11. **Validation still outstanding** (blocked on hardware or accounts, not design):
    - Windows: the cross-host SMB race against the Mac, S8 as a non-elevated user with real agent turns, an iGPU/hybrid run, and HEVC without the extensions;
    - a Linux real-desktop run (vsync, Wayland/X11 session) and Linux S3b latency;
    - sync-service rows of S10;
    - These gate the cross-platform claims of D4/D31 before sub-project 6.

12. **Sub-project 2 decisions:**
    1. **Schema direction:** Rust `fin-core` is the source of truth for model, op, diff and error types → `schemars` JSON Schema (`packages/core-types/schema/fin-core.schema.json`, committed) → generated TS (`packages/core-types/src/generated.ts`, committed). Effect Schema defines only the RPC envelopes and treats transactions/snapshots as JSON validated by Rust.
    2. **Rational JSON form:** a string `"n/d"` in lowest terms with `d > 0`, or `"n"` when `d == 1` (e.g. `"1001/30000"`, `"12"`). Parsing rejects floats.
    3. **Entity IDs:** short, readable, project-global: `a<n>` assets, `t<n>` tracks, `c<n>` clips, `tl<n>` timelines. Allocated by `fin-store` from one per-project counter table at commit time (one writer per project makes this unique across branches). Transactions refer to entities they create with placeholders `$<name>`; the committed transaction and the response carry the resolved bindings.
    4. **Editing semantics (sub-project 2):** all three clip ops are **ripple** edits on one track (later items on the same track shift; other tracks untouched). Inserting strictly inside a clip is rejected (`INSERT_INSIDE_CLIP`, fix: insert at the clip's start or end). Minimum clip duration is one frame at the timeline rate.
    5. **Local transport:** Effect RPC with NDJSON serialization on a Unix socket `<server-data>/fin.sock` (mode 0600) or the Windows named pipe `\\.\pipe\finisher-<username>` (for the default server-data; any other server-data uses `finisher-<username>-<hash>`, 12 hex chars of SHA-256 of its lower-cased path, because pipe names are machine-global — clients read the name from `finisherd.json`); WebSocket on `127.0.0.1` (port written to `<server-data>/finisherd.json`, mode 0600, with a random bearer token the WS client must send; **superseded by item 18**: the token is gone, a WebSocket needs a one-time ticket minted over a proved connection, and the socket moved to `<server-data>/run/fin.sock`). Pairing/remote auth is sub-project 5.
    6. **Server data dir:** `FIN_SERVER_DATA` if set; else macOS `~/Library/Application Support/Finisher`, Linux `${XDG_DATA_HOME:-~/.local/share}/finisher`, Windows `%LOCALAPPDATA%\Finisher`.

13. **Sub-project 4A, durable storage (as built, 2026-11-05):** the design of §6.7 and §6.8 as implemented is recorded in `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §3, which wins over this document where they differ.
    - **The §27.9 "v3" lease is implemented** (`fin-store::lease`), with these amendments (sub-project 4 spec §3.5):
      - stale after 45 s of server time on every storage kind, not 30 s;
      - takeover needs two stale probes ≥ 5 s apart, each with a round trip ≤ TTL/4, *and* the identical record seen for ≥ 25 s on the observer's monotonic clock. A live NAS holder is never taken over, even with `--confirm`;
      - probe samples landing more than 1 s below the extrapolated server time are rejected;
      - the monotonic clock counts time asleep;
      - a claim above the holder's epoch that is younger than 45 s loses the lease (claims are the authority on epochs), and each acquisition creates a single claim at `base + 1`;
      - a commit trusts a full check that passed within the last 1 s;
      - a restart re-takes its own lease at once through an OS lock in server data, never in the project folder.
      - a clean close with nothing left unexported writes a final `released` record, which any server takes at once through a fresh claim on local and network storage; on a sync folder another server needs `takeover --confirm` (the holder may re-take it offline, and an automatic take there would fork), while the releasing server re-takes its own at once. A crash or a drop releases nothing.
    - **The folder:** hash-chained, write-once segments labelled by commit epoch; reader-side epoch rule with rewind of a lost applied line; quarantine instead of deletion; rebuild with salvage; verify; daily and pre-migration backups; two-phase compaction into packs that keep full history.
    - **§6.7 polling:** project folders are polled (local 2 s, network 1 s, sync 10 s), not watched, and the heartbeat is 5 s, not 15 s.
    - **Still outstanding:** cross-host and sync-folder validation (sub-project 4 spec §3.13). This replaces the "Still to validate" line of item 9 for the lease.

14. **Sub-project 4B, history (as built, 2026-11-06):** the design of §6.3–6.6 for branches, undo, merge and live sync as implemented is recorded in `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §4 (with the §3 places it changed), which wins over this document where they differ.
    - **All branch state is derived from the log** (`branch` and `branchSet` records on the parent's log; `merged` from merge copies), so branches sync through the folder like edits; branch ids are `br<n>`, names are display only. A branch made under one id on two servers across a takeover is told apart by its `branch` record (epoch, then hash).
    - **§6.4 amendments:** undo and redo append records and never truncate; a redo is a unit of its own; stacks are dropped only when one of the branch's records is copied by a merge *from that branch into a branch that is not its descendant*, never by a cherry-pick; merges are transitive and judge "already there" by origin root; merged copies keep the source's entity ids and are one unit of the merging author on the target. Merge conflicts are returned as a list (`CONFLICT` `details.conflicts`); turning them into review items is sub-project 5.
    - **Rebase (§6.5):** positions map through the item edge they were written against (sub-project 4 §4.3 *Anchor mapping*, 2026-11-09), falling back to exact per-track shift maps with ProseMirror-style mirrored mappings; per-entity conflicts (`REMOVED`, `SAME_EDGE`, …); every op re-run at the head with full policy.
    - **§6.8 branch archiving:** archived branches are kept and hidden; squashing them is deferred beyond sub-project 4.
    - **Rewinds cascade** to descendant branches whose `branch` record was lost; quarantined records come back as `recovered-*` branches (`fin project recover`).
    - **Still outstanding:** cross-host validation (sub-project 4 spec §4.8).

15. **Sub-project 4C, edit breadth (as built, 2026-11-07):** the model, edits, evaluation, captions and text measurement of §6.2–6.4, §7, §9 and §12.3–12.7 as implemented are recorded in `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §5 (with the §3 and §4 places it changed), which wins over this document where they differ.
    - **Model and edits:** several timelines, bins and markers; video, audio and caption tracks; items of kind clip, caption, graphic, image, adjustment and nested with common fields, effects, keyframes and link groups; transitions at cuts; a settings registry behind generic `param.set`, `keyframe.*` and `effect.*`; structural edits with explicit modes, each with an exact inverse, a footprint, a shift map and a content map. Schema version 2, with frozen upcasters, so every earlier project opens with the same state.
    - **Evaluation:** `fin-core::eval` produces deterministic frame and audio plans (`f64` with `+ − × ÷ sqrt` only, a float gate, a plan-hash corpus byte-identical on Linux, macOS, Windows and wasm32). The compositor and mixer of sub-project 6 consume only these plans.
    - **§27.10 amended: fonts are fetched and pinned, not bundled.** `fin-text` (cosmic-text, no swash) measures from fonts named by SHA-256: projects pin exact files, the server fetches them on demand from a pinned, licence-gated catalog into a content-addressed cache, and a missing font leaves a caption unmeasured without blocking an edit. Item 10's condition for identical output, "fonts always bundled, never taken from the system", now reads **"always pinned bytes, never taken from the system"**.
    - **Still outstanding:** cross-platform validation (sub-project 4 spec §5.10).

16. **Sub-project 5C-1, the job engine (as built, 2026-11-08):** the shared job system of §9.9 as implemented is recorded in `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` §6 (§6.0–6.6 and §6.8–6.12; §6.10 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Shape:** `fin-jobs`, `fin-jobhost` and `fin-workers` (§7); spawning in `finisherd`'s process through `fin-node`, behind a `Spawner` hook that sub-project 7's `fin-sandbox` implements; jobs persisted in `control.db`; a pure, property-tested scheduler over resource pools; warm workers, helpers and mapped files; retries, poison handling and isolation; `job.done` and `worker.exit` into the diagnostics journal.
    - **Kill trees are host-owned on every OS:** a host, group and leaf Job Object hierarchy on Windows (processes created suspended, spawned through a broker so no pipe handle is ever inheritable), delegated cgroup v2 on Linux where available, process groups elsewhere, and on Unix a watchdog process that reaps the groups if the host dies.
    - **Deviations from this document and from the sub-project 5 design:** with process groups (macOS; Linux without a delegated cgroup) a `setsid` grandchild survives cancel and host death until sub-project 7 denies process creation to workers; a graceful stop spends no attempt of a resumable job; warm kinds run cold under a sandbox until 7C grants per-job paths.
    - **Still outstanding:** the cross-platform run of the whole engine on macOS and Windows 11 (5C-1 Task 14), the held-files check there, an endpoint-security check of the Windows spawn broker, and the job RPCs (5C-2).

17. **Sub-project 8A, packages, registries and lifecycle (as built, 2026-11-08):** the plugin manifest, `.finpkg` packages, local-folder TUF registries, install plans and approvals, bundled plugins and the first content consumers of §14 and §15 as implemented are recorded in `docs/specs/2026-11-07-sub-project-8-plugins-design.md` §4–6 and §23 (§23.1 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Shape:** `fin-plugin-api` (pure), `fin-registry` (the TUF client and editor over `tough` 0.24 on `aws-lc-rs`, the strict package reader, the store, plans), `fin-plugin` (publisher tooling, not shipped); `fin-node` runs the registry on its worker thread; `finisherd` keeps registries, plugins, grants and plans in `control.db` and drives **plan, then approve, then install**. Nothing a plugin ships runs in 8A: font catalogs and caption styles are active at install, and code plugins install disabled until 8B.
    - **Amendments to §14 and §15:** git registries are local folders (§15); packages carry no signature of their own; third-party code plugins install behind a high-risk `thirdPartyCode` warning and an explicit acceptance on every install and update (§14.4, D8); only a person's plan can be approved, and only a person approves it; registry folder paths are shown to people only; `fin-plugin validate`, not `fin plugin validate`, is the offline check.
    - **Still outstanding:** the cross-platform run of 8A on macOS and Windows 11 (Task 15), the code-signature check of bundled plugins (`bundledIntegrity` is `hashesOnly` until sub-project 11), the first-party signing-key ceremony, and `finisherd --plugin-dir` and the code runtimes (8B).

18. **Sub-project 5A, principals, local credentials and scopes (as built, 2026-11-08):** §16 (auth, security), §21.1 (sources and human-only operations) and item 12.5's local transport as implemented are recorded in `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` §3 and §4 (§4.15 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Trust comes from credentials, never from transports:** every connection proves a key in a mutual HMAC handshake bound to the environment id and the canonical endpoint (`local.key` for `fin` and the user's tools, `console.key` for `finisherd <command>`, a derived key for each `agent` and `mcp` credential); keys rotate at every start; `fin` sends nothing without a credential and checks the server's proof before anything else. The Unix socket lives in `<server-data>/run/` apart from `<server-data>/auth/`; on Windows `fin-node` serves the named pipe itself with its own security descriptor and peer checks. The WebSocket has no bearer token: it needs a one-time ticket in `Sec-WebSocket-Protocol`, behind Host and Origin checks. Protocol 2.
    - **One middleware chain** (authenticate, resolve, authorise, policy, confirmation, handler, after) gives every RPC its scopes, all required; references are resolved by the store before any rule; branch limits and a revoked credential are re-checked inside the store's write transaction. `fin` gains exit code 7 (denied).
    - **§21.1 amended:** sources and actors come from the principal, not the transport (`console` and `mcp` are new sources); consent changes, purges, `project default`, content exports, confirmed takeovers and relocations are human-only, done through a TTY-gated console that asks for a typed, server-issued code; training is turned on only by a device (the app's onboarding), by hand in `settings.json` or through `FIN_TRAINING`; exports carry content only on request.
    - **Not a boundary yet:** until sub-project 7's sandbox (7C), an unsandboxed agent harness runs as the owner and can read `auth/console.key` and `auth/local.key`, so human-only operations and credential scopes bind only harnesses that use `fin` or MCP (owner decision 6, documented in the README).
    - **Still outstanding:** the cross-platform run of 5A on macOS and Windows 11 and its measurements (5A Task 14; Windows has run only the pipe listener's own tests), pairing and devices (5B).
19. **Sub-project 6A, media foundations (as built, 2026-11-08):** the first sub-batch of the media engine as implemented is recorded in `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` §25 (§25.1 marks every decision As built or Deviation), which wins over this document where they differ.
    - **Shape:** `fin-media`, `fin-container` (over `mp4-atom`), `fin-codecs` (dav1d decode and SVT-AV1 encode, each behind a C shim), `fin-compositor` (a wgpu 30 compositor beside the CPU reference that is its oracle), `fin-shm` (the mapped-file channel); the `media` family of `fin-workers` with `media.look` and `media.capabilities`; `fin look` and `fin media caps`; media fields in `job.done` and the `media.capabilities` and `render.stats` diagnostics kinds.
    - **Amendments to §12.1 and §27.3:** AV1 decodes with dav1d (built with the `cc` crate; `rav1d` was measured and dropped); mip levels are separate textures; a frame's file name carries its size; workers write and the host moves outputs through `fin-shm`, by copy from a warm worker.
    - **Still outstanding:** the cross-platform run of 6A on macOS and Windows 11 and a hardware Linux GPU (spec §25.6), a green CI run on GitHub, the worker sandbox (6B-1 Landlock, 6G the full profile).
20. **Sub-project 7A, the agent runtime core and the built-in agent (as built, 2026-11-08):** §8 (sessions, providers, the built-in agent, budgets), §9's `FIN_CALL` and agent credentials, §16's `ModelGateway` and secrets, and §21.1's agent kinds as implemented are recorded in `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §1–13 (each 7A part marked *As built (7A)*) and §24 (§24.1 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Shape:** the runtime in `finisherd` (`apps/finisherd/src/agent/`): sessions, runs and nodes in `control.db` (the `agent` migration chain), interrupted on a crash and resumed without re-running a tool; one adapter contract with the scripted `fake` harness and the built-in loop over one OpenAI-compatible Chat Completions client with an OpenRouter preset (the pasted key, the only secret Finisher stores) and a local preset (no key); the tools `fin` (argv, no shell) and three workspace file tools.
    - **Sessions are principals:** each has its own root branch (`agent.<role>-<n>`) and an `agent` credential whose id is the session id, scopes from its mode (`plan`, `draft`, `auto`), writes confined to its branch subtree and paths to its project, its workspace and its project's libraries; `fin` under that credential never falls back to `local.key`, keeps its default branch and tries per session on the server, and takes its project folder from `FIN_PROJECT_DIR`; the server sets every credential principal's author and records every agent commit in `session_txs`, kept for the project's life.
    - **Recording:** metadata to the diagnostics journal, content only under training to the separate agent-trace store, with provenance on every session and turn; outcomes (merged, undone, reverted, abandoned) are tracked for 5E's `review.verdict` (registered at version 1 by 5E, so the tracker now emits it; outcomes stored before that are not back-filled, §27 item 25); the counsel gate `training.closedModelTargets` exists with the default `pendingCounsel`.
    - **Not a boundary yet:** before 7C every host runs agent tools unsandboxed, with the persistent warning `SANDBOX_DISABLED {reason: before7C}`.
    - **Still outstanding:** real-provider sessions and the cross-platform run on macOS and Windows 11 (7A Task 15); 7B–7H.

21. **Sub-project 5D, the library indexer (as built, 2026-11-08):** the library design of §6.7 and §20 (scanning, volume identity, placeholders, the catalog, stages, search and lookup) as implemented is recorded in `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` §7 (§7.8 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Shape:** `fin-library` (types, raw paths, enumeration per OS, the walker, the safe opener, probe and hash entry points; no process of its own), the `library` family of `fin-workers`, root probes in `fin-node`; in `finisherd` one catalog writer thread and one reader thread, with `control.db` holding only the `libraries` table.
    - **Every reader of a library file uses `fin_library::open_for_read`** (raw name chain, no links followed, placeholders refused, identity checked), enforced by clippy `disallowed-methods` in the crates that read originals; sub-projects 6 and 8 follow the same rule.
    - **Deviations:** no listing refresh on macOS shares (libraries are read-only); Linux FUSE sync roots are metadata-only unless `hydrate`; pools per volume with a separate poll slot; library aliases never grant reach.
    - **Still outstanding:** cold scans, the macOS and Windows end-to-end runs and the share figures (5D Task 17).
22. **Sub-project 7C, the OS sandbox (as built, 2026-11-09):** §8.4 as implemented is recorded in `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §25 (what is built, the deviations, the `READY` table and the residual risks), which wins over this document where they differ.
    - **Shape:** `fin-sandbox` builds one `SandboxPolicy` per process from typed inputs and applies the `agent`, `hook`, `worker` and `plugin` profiles: Linux Landlock (ABI ≥ 3) through the launcher `fin-sandbox-exec` (which stays the parent as a subreaper), a worker's self-sandbox or a plugin's `pre_exec` steps; macOS Seatbelt; Windows AppContainer with per-session capability SIDs, job objects and the ACL broker in `fin-node`. 5C's job host spawns through `SandboxSpawner`; warm workers get per-job grants (Linux); `fin` reaches the server from a Linux sandbox over the loopback agent listener (`tcp:`).
    - **Deviations:** the seccomp filter was deferred to a person (owner decision 2026-11-08) and then built by an agent (owner decision 2026-11-18, reversing it; sub-project 7 spec §25.2), so Linux pathname sockets are both refused by it and hidden from agents and hooks by a namespace (where user namespaces work); the Windows suites prove the configuration and compute denials with `AccessCheck` (no escape attempts, owner decision); Node tools with piped stdio fail fast in a Windows container (`WINDOWS_NODE_PIPES`).
    - **Not a boundary yet by default:** `fin_sandbox::READY` is empty until the validation hosts pass each profile (7C Task 16), so a release build still runs every profile unconfined with `SANDBOX_DISABLED {reason: profileNotReady}` (item 20's `before7C` is gone). Supersedes item 18's and item 20's "Not a boundary yet" on each OS once its profiles are in `READY`.
    - **Still outstanding:** Task 16 (validation on the three OSes), the Windows escape tests, the macOS launcher's `setsid` handling, per-job grants on Windows.

23. **Sub-project 5B, pairing, devices, remote access and environments (as built, 2026-11-09):** §16 (pairing, sessions, transport, secrets) as implemented is recorded in `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` §5 (§5.12 maps every decision of its plan to As built or Deviation, §5.13 lists the owner decisions and review fixes, §5.14 the residuals), which wins over this document where they differ.
    - **Shape:** one-time pairing offers (a `finisher://pair` link and QR code, a 256-bit secret in the fragment, at most 10 minutes) approved by the owner on the console or a device after comparing a six-digit safety code; devices are human principals holding every scope, proving with a P-256 key through DPoP (RFC 9449, server nonces) for 15-minute tokens and 30-second WebSocket tickets; revocation ends tokens, tickets and live connections at once.
    - **Transport:** remote access is off until `finisherd remote enable` or `FIN_LISTEN`; off loopback it is TLS only, with a self-signed certificate made from the environment's identity key (pinned by SPKI) or the owner's certificate files (verified normally, then the `envId`); per-listener Host and Origin checks and connection pools.
    - **Amendments to §16:** certificate rotation is re-pairing (`finisherd tls rotate`), not a statement signed by the old key; device confirmations: only a device's `server.stop` needs a challenge code, sent by the app after its own dialog; devices name server paths only inside allowed roots; copied server data is refused (`ENV_MOVED`) until `env adopt` or `env reset`; secrets live in the OS keychain when it answers without a prompt, else in private files, optionally wrapped with `FIN_SECRETS_KEY_FILE`.
    - **Still outstanding:** the cross-platform and cross-host run (5B Task 15); sub-project 9's device key storage, pairing pages, `TLS_PIN_MISMATCH` and the `server.stop` dialog.
24. **Sub-project 8B, the plugin runtime (as built, 2026-11-12):** the plugin host as implemented is recorded in `docs/specs/2026-11-07-sub-project-8-plugins-design.md` §3 and §24 (§24.1 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Shape:** a code plugin is a worker of one `plugin` family on the `fin-jobs` envelope (not a separate JSON-RPC stream, amending D8 for plugins), keyed by plugin, version, project and effective authority; commands are `plugin.command` jobs committed through the chain's `tx.commit` under the invoker with `Tx.via`; host calls are `project.snapshot`, `project.view`, `log`, `net.fetch`, `net.read`; the Rust and TypeScript SDKs and developer mode (`finisherd --plugin-dir`) are built.
    - *Superseded in part (owner decisions 2026-11-19, D45, D46, D53); built (#310, #311, #312):* the plugin protocol gets its own version on top of this envelope, files reach a plugin as named handles, plugin data is keyed by plugin + project + subject or session instead of the effective authority, the SDKs re-export a curated set of `fin-core` types, and the host upcasts older plugins' ops (§7, §14.1, §14.4).
    - **Amendments to §16:** no plugin is OS-confined before 7C's `plugin` profile is enforced on an OS (the sandbox wording of §16 should say so, plugins spec §22 item 23); egress is brokered HTTPS with the address checks of §16 and no secret injection until 8G; `PLUGINS_UNCONFINED` shows while any enabled code plugin runs unconfined.
    - **Status (2026-11-29; plugins spec §24.4 is the one validation record):** confinement is enforced since the `plugin` profile entered `READY` on Linux, macOS and Windows (#444), with 7C's follow-ups listed there; the cross-platform run and budgets (Task 19) ran on 2026-11-22 (#194), the budgets inside §15.4 there, and the cells still owed are listed there; the empty plugin transaction is decided (owner, 2026-11-18, #195: a no-op). Hook handlers (Task 17) are built by 7F (item 27) and the `fin-plugin-test` harness (Task 14) is built. *(As written 2026-11-12, this line listed confinement, Task 19 and the empty-transaction question as outstanding.)*
25. **Sub-project 5E, the review workflow (as built, 2026-11-12):** §6.4 ("conflicts become review items") and §11.3 (per-transaction accept/reject) as implemented are recorded in `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` §8 (§8.8 maps every decision of its plan to As built or Deviation, §8.9 lists the owner decisions and review fixes, §8.10 the residuals), which wins over this document where they differ.
    - **Shape:** a `branchReview` item holds a change list planned at a snapshot of both heads; a person accepts or rejects each origin transaction, and a merge copies only what was reviewed (`include` and `sourceUpTo`, checked inside the merge's write transaction), so a commit that lands on the source afterwards is never merged by it. A rejection is a **`drop` record in the op log** of the target branch (record format 3 for that kind only; derived index `m0004_drops`), so it syncs, survives moves and rebuilds, and keeps a later plain `fin merge` from bringing the transaction back; `DROPPED` is reported in `excluded`, not `skipped`. Merge conflicts and plugin suggestions are review items too.
    - **Protected branches** (default `main`) refuse writes from principals without `branch.protected`, at the chain's policy stage and again inside the store's write transaction; `local` keeps the scope, agents and MCP credentials do not. Before 7C this binds credentials, not a raw shell that can read `local.key` (README "Security model").
    - **Auto merge** exists as a server-internal path with all its checks and tests, and enabling it answers `AUTO_MERGE_UNAVAILABLE` until sub-project 10 records QA-gate and critic verdicts. `review.verdict` v1 is registered, so 7A's outcome tracker emits.
    - **Still outstanding:** the cross-platform and mixed-version run (5E Task 13); sub-project 10's verdicts and the flag; sub-project 7's delivery of `changesRequested` as a turn.
26. **Sub-project 7B, subagents, roles, rules and approvals (as built, 2026-11-12):** §8.3 (roles, modes, command rules, approvals), §8.6 (saved prompts) and §9's `fin agent` and `fin approval` as implemented are recorded in `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §3–7, §9.1, §9.4, §13.1 and §15 (each 7B part marked *As built (7B)*) and §26 (§26.1 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Shape:** command rules (`allow|ask|deny` on command globs) from the `managed`, `local`, `project` (trusted only), `user` and `role` layers, combined deny > ask > allow and enforced in `finisherd`'s chain for every `agent` call against the exported registry (`packages/contracts/registry.json`); an `ask` for a running session is a durable approval card (`APPROVAL_PENDING`, exit 8) with one-time exact grants and `remember` writing a visible rule; roles are complete data (prompts, rules, tools, spawn); a session spawns children on child branches (`fin agent spawn|wait|ls|send|stop|rollback`) with budgets carved from its own, up to depth 3 and 8 live per root; per-server live limits queue runs; rollback to a run; compaction in the built-in loop; saved prompts for people.
    - *Superseded in part (owner decisions 2026-11-19, D42, D43); not built:* a parent can also add a child as a co-writer of its own branch, with review, rollback and budgets per author; once that is built, provider-native subagents run under the parent session (§6.5, §8.1).
    - **Deviations:** child and critic branches are named with `.` (`<parent root>.<role>-<n>`, `<reviewed>.critic-<n>`); a grant is consumed in `control.db` before the write (a crash loses it, never doubles a write; owner decision); a `review.request` leaves a notice instead of ending the run; only tokens and money are carved.
    - **A rule decides on what the call acts on** (#20, 2026-11-26): a policy that reads a branch head to decide (`where.minutesOver`'s timeline end) hands that read to the handler, which acts on it and never reads the head again, so a commit between the decision and the handler cannot change what was decided (sub-project 7 §7.2).
    - **Not a boundary yet:** rules and approvals bind calls through the server; before 7C's profiles are in `READY` an agent's tools run unconfined (item 22).
    - **Still outstanding:** cross-platform validation (7B Task 14); 7D/7E's permission mapping and provider rollback; sub-project 10's verdicts, `AUTO_MERGE_AVAILABLE` and the `autoMerge.roles|into` console flag, so nothing merges automatically yet. (7F's `PreMerge` and `BranchReady` hooks are built: item 27.)
27. **Sub-project 7F, hooks (as built, 2026-11-14):** §10 as implemented is recorded in `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §9 (§9.5 maps every decision of its plan to As built or Deviation) and §27, which wins over this document where they differ.
    - **Shape:** the events of §10 except `PreOp`/`PostOp` fire at the points the spec names; a hook answers `allow | block {reason} | context {text}`; command hooks run in 7C's `hook` profile with a cleared environment and a private temp, project hooks only after a person trusts a hash that covers the hooks file and every project file they name, plugin handlers as `plugin.hook` v1 jobs (host API 1.2.0) gated by `hooks:observe`; a block is audited `hook.block` and answered `HOOK_BLOCKED`; 7B's `PreMerge` and `BranchReady` points and the 80 % `Notification` are wired.
    - **Amendments to §10:** `modify` and `PreOp`/`PostOp` are cut from v1, so `hooks:modify` grants nothing; hook configuration is files, not settings RPCs; a point with no hook costs one map lookup plus one `stat` per configuration file that applies, the trust record and the plugin rows, not a bare lookup.
    - **Still outstanding:** cross-platform validation on macOS and Windows 11 and the latency figures (7F Task 13); `PreRender`/`PostRender`, which parse and stay inert until 6E registers a render job kind.
28. **Sub-project 7D, the Claude Code adapter (as built, 2026-11-14):** §27.5 (the Claude Code launch and its stream-JSON protocol), §27.6 (the Windows shell) and §22's Claude Code rows as implemented are recorded in `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §4.5 (rewritten as built), §4.7, §8.6, §12.3, §13.1, §15, §16.1 and §28 (§28.1 maps every decision of its plan to As built or Deviation), which wins over this document where they differ.
    - **Shape:** the unmodified CLI (floor 2.1.321, never bundled) runs per session in the `agent` sandbox on the user's own sign-in, which the user creates with the CLI's own flow (`finisherd provider signin claudeCode` prints the command and runs nothing); isolation without `--bare` comes from a per-session config dir, `--setting-sources user`, `--strict-mcp-config`, a `--tools` allow-list and a free capability probe plus a per-instance `system/init` check; every tool call is routed to the runtime by `ask` rules and decided by 7B's `permissions.ts`; usage is charged per turn to the ledger; steers are held and handed back; a crashed `finisherd`'s orphan CLI is swept at recovery; a CLI's own `fin` calls are attributed by the argument hash `fin` now sends. The harness is behind `agents.claudeCode.enabled`, on by default since the owner decision of 2026-11-16 ("ship", sub-project 7 spec §8.6.4): only an explicit `false` turns it off, and an unusable value or `settings.json` reads as off.
    - **Deviations:** `--tools` is an allow-list, not a deny-list built from `init.tools`; the brokered Windows shell is served by `finisherd`, not `fin-sandbox`, and is off until the Windows validation; the sign-in store is a directory the sandbox grants, not a link.
    - **Still outstanding:** cross-platform validation with the real CLI (7D Task 18, Gitea issue #171: macOS, Windows 11, a signed-in run under the launcher, token refresh under the sandbox); the counsel item (Gitea issue #91) before the harness is enabled by default.
29. **Sub-project 6B-1, stateful platform codecs and proxies (as built on Linux, 2026-11-14):** the second sub-batch of the media engine as implemented is recorded in `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` §26 (§26.1 marks every decision of its plan As built or Deviation), which wins over this document where they differ.
    - **Shape:** backend vendor classes and one encoder policy function (`fin_media::backend::encoder_allowed`: exports, QA renders and mattes never on a `gpu` encoder; proxies on any hardware encoder; no built-in HEVC encoding), backend choice and the `ENCODER_HUNG` fallback in `fin-codecs`; HDR tone mapping (BT.2390) and edge-only gamut compression at `RENDER_VERSION` 2; model v5 `VideoInfo` display, rotation and pixel aspect with `asset.reprobe` and `media.probeDeep`; WebM/Matroska demux; the media cache (`cache/media/index.db`, written by `fin-node` only) with pins and LRU eviction; `media.proxy` (one frame per original frame, the original's sample table kept) and the `proxy540` library stage; `media.thumbs`; `media.look` from proxies; capability URLs as the only HTTP route to media bytes; media workers on 7C's Linux Landlock `worker` profile where it is enforced (its `READY` row is not set yet, so release builds run them unconfined with the `SANDBOX_DISABLED` warning); `media.capabilities` journal `kv` 2.
    - **Amendments to §12.1, §12.2 and §27.3:** proxies were video-only until 6C's recipe v2 (landed: Opus audio); every proxy is SVT-AV1 until a hardware H.264 encoder lands; VP9 decode through libvpx moves to 6B-2; media bytes are served only through `GET /media/cap/<token>/<file>`.
    - **Not built:** VideoToolbox, Media Foundation and the capability probe (6B-1 plan Tasks 4–8), carried forward to macOS and Windows 11 hosts; until then H.264, HEVC, VP9 and ProRes are `CODEC_UNAVAILABLE` on every OS.
    - **Still outstanding:** Tasks 4–8; the cross-platform validation (spec §26.8, plan Task 21) and a green CI run on all three OSes; the open owner questions of spec §26.7 (the proxy quality tolerance, cold proxy-read looks under Landlock, among others).
30. **Sub-project 6C, audio (as built, 2026-11-14):** the audio engine as implemented (§12.1 codecs, §12.2 proxies, §12.7 audio and the codec-patent bullet of §18) is recorded in `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` §27 (§27.1 marks every decision of its plan As built, Partly built, Deviation or Not yet built), which wins over this document where they differ.
    - **Shape:** `fin-audio` (scalar `f32` mixer with WSOLA, the four built-in effects, a true-peak limiter and BS.1770 loudness, bit-identical native and `wasm32-wasip1` under the A0 corpus, `audioVersion` 2), decoders through symphonia and libopus, Linux-only AAC (symphonia decode, vendored vo-aacenc encode), `pcm48`/`pcm16m`/`wave` cache recipes, Opus audio in proxies, `fin listen`; model v6.
    - **Amendments:** decoders are not bit-identical across OSes (the A0 guarantee starts after decode); the dynamics detector uses fixed-order polynomials instead of `libm` (owner-approved exception).
    - **Still outstanding:** AudioToolbox and Media Foundation AAC and audio probing (blocked on 6B-1 Tasks 4–8); cross-platform validation on Linux x64 and Windows (spec 6 §27.4); counsel item 6.1 (AAC patents) unchanged.
31. **Owner decisions of 2026-11-16 (readiness audit of 2026-11-16, D1–D7).** Recorded where readers look: D1 (per-device id namespaces, per-branch logs and leases, a sticky recorded storage kind, mobile defaults to a sync folder) in §6.5 and §6.7; D3 and D4 (one idempotency scope, one timeout budget table) in §9; D5 (host API 1.x and the model contract pre-release until sub-project 11, the op-semantics rule) in §6.6 and §14.4. These win over earlier entries of this section where they differ; item 9's lease mechanism stands, and D1 changes what one lease covers (a branch, not a project). D2 is recorded in the agent spec §7.1 and §7.4 and D6 in the media spec §8.2; D7 (process: CI, tracker, branches, and its tracker part as replaced on 2026-11-18) is in `docs/decisions/process.md`.
32. **Sub-project 6D, layers (as built on Linux, 2026-11-19):** the media engine's layers as implemented (§12.3–12.5, §12.8's per-item frame blending, §27.10's thorvg and caption conclusions) are recorded in `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` §28 (§28.1 marks every decision of its plan As built or Deviation), which wins over this document where they differ.
    - **Shape:** effects (`colorAdjust`, `lut`, `blur`), adjustment layers, nested groups, masks with `matte` assets (`fin asset add --matte`, `media.matteEncode`), images, SVG (checked by `media.svgCheck` in a throwaway worker), Lottie through native thorvg v1.1.3 (`media.templateCheck` gating commits and looks), captions rasterised by `fin-captions`, `fit` and `frameBlend`; premultiplied RGBA in both compositors; model v7, DB 9, `RENDER_VERSION` 4.
    - **Amendments to §27.10:** native thorvg is pinned to its newest release tag (v1.1.3), not to the thorvg inside dotlottie-web, so native/preview Lottie parity must be measured again by 6F; SVG and JPEG rasters are not cross-architecture T0 (their SIMD dependencies); SVG text is shaped by usvg with pinned faces only.
    - **Still outstanding:** the macOS, Windows and hardware-Vulkan validation rows (spec 6 §28.5; Gitea issues #235, #234, #269), and the residuals listed in spec 6 §28.6.
33. **Sub-project 6F, preview (as built on Linux, 2026-11-28):** the preview engine as implemented (§12.3, §12.7's scheduler and A/V budgets, §27.2, §27.10's Lottie parity) is recorded in `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` §29 (§29.1 marks every decision of its plan As built, Deviation, Partly built or Not yet built), which wins over this document where they differ.
    - **Shape:** `fin-wasm` (one crate, a `wasm-bindgen` build for the render worker and an import-free worklet build), `@finisher/preview` (a headless player: decoder pool and frame ring, Opus audio into rings and the worklet mixer with a mix-ahead fallback, arch §27.2's audio-clock scheduler, dotlottie-web in a worker, a no-WebGPU fallback of server frames and a `<video>`), server-rendered scrub frames (`media.previewFrames`, lossless WebP through capability URLs), and the harness served by `finisherd --preview-harness` under COOP/COEP and driven in Chromium and both Electron builds.
    - **§27.10, the measured pair:** native thorvg v1.1.3 and dotlottie-web 0.82.1 are pixel-identical on the generated T2 corpus (504 frames, straight RGBA); the live preview's re-premultiplication can be 1 level (1/255) below native on a semi-transparent pixel (accepted, owner 2026-11-27).
    - **Amendments:** the browser ingests video through the planes path where Chromium's `copyExternalImageToTexture` conversion fails T1 (it does on every shell tested); the proxy codec goes per request, not in a handshake; the worklet mixer reads its sources by bounded copies, not a shared memory.
    - **Still outstanding:** the macOS, Windows and Linux real-desktop rows (spec 6 §29.5; Gitea issues #810, #811, #812), including §12's *(verify)* of hardware H.264 decode with Electron's open-codecs ffmpeg, arch §27.11 and the display constants; the compositor provider is not yet the default (spec 6 §29.6).

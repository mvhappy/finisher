# Mobile app with limited offline editing: decisions

Owner decisions, 2026-11-08. This is a decision note, not a design. The design is **Sub-project 12: mobile core and offline editing**, a later sub-project that is not planned yet. It supersedes the bare "mobile" entry in the "After v1" row of §24 of the architecture spec.

- **Amended 2026-11-19 (owner): architecture audit decisions.** Arch D39, D40 and D44 add the "Versions", "Assets" and "Undo" bullets to §2; arch D55 and D38 amend its "Storage and sync" paragraph.

## 1. Decisions

1. **Native iOS and Android apps.** They share the Rust core (`fin-core`, `fin-store`; the project format is SQLite). They use the OS's own decoders and encoders: VideoToolbox/AVFoundation on iOS, MediaCodec on Android.
2. **Without a server, the phone does simple editing only.** Allowed offline:
   - import from the camera roll;
   - trim, split, reorder, delete, ripple;
   - simple transitions: cut, dissolve, fade;
   - typed text overlays and manually typed captions, with built-in styles and bundled or pinned fonts only;
   - volume, fades, one music track;
   - simple adjustments: brightness, crop, rotate, speed;
   - undo/redo and full history;
   - export at phone resolution with the OS encoder;
   - preview playback.
3. **Server-only** (the phone needs a server for these):
   - AI agents and prompt editing;
   - transcription and automatic captions;
   - library indexing (NAS, cloud folders);
   - plugins, especially code plugins;
   - masks, mattes, advanced effects, colour grading;
   - font fetching and plugin caption styles;
   - heavy exports (4K, many layers, other codecs);
   - review workflow and sharing;
   - diagnostics and training-data upload.
4. **Sync.** Phone edits are a branch. On reconnect the branch syncs and merges like any other branch (4B history), with conflicts shown as usual. Footage shot on the phone uploads to the server.
5. **Server projects offline.** "Make available offline" downloads small preview copies (6B-1 proxies). The phone edits against them, and the final full-quality render happens on the server.

## 2. Implications (follow-ups for the owning plans)

- **5B (pairing, device principal):** the device principal and pairing already cover phones. Sync needs a device-scoped project/branch sync RPC (push/pull of branches, media upload). **It is not in 5B yet; follow-up.**
  - **Media upload, designed (remote ingest, `docs/superpowers/plans/2026-11-28-remote-ingest.md`):** the `ingest.*` RPCs plus a chunked, resumable `PUT|HEAD /ingest/<sessionId>` route put a phone's footage into a server project's `sources/`. **Client rule:** a phone or web client hides every import, add-media and "import from camera roll to server" command unless `server.hello`'s `capabilities` lists `ingest.begin` (arch D39, client-contract D-6; `canImportRemotely(capabilities, platform)` in `packages/contracts/src/ingest.ts`). A desktop shell (`macos | windows | linux`) on the server's own machine imports by path as today, and `fin` is unchanged. Until the server lists it, a remote client has no way to send bytes, so it must not offer import.
- **6B-1 (proxies, VideoToolbox):** the VideoToolbox work is reusable on iOS. **Follow-up:** add a small phone-sized proxy tier to the offline downloads. The capability-URL media fetch suits downloads.
- **Determinism:** phone renders must match the server (T0/T1 on mobile GPUs: Apple GPU, Adreno, Mali). **Follow-up:** add mobile to the cross-platform matrix later.
- **Builds:** `fin-core` and `fin-store` must build for `aarch64-apple-ios` and `aarch64-linux-android`. Known blockers and risks to check first:
  - native dependencies: SQLite (bundled build per target) and the dav1d assembly (per-target toolchain flags);
  - SVT-AV1 is not needed on phones, because phones do not encode AV1; keep it out of the mobile build.
- **Versions (owner decision 2026-11-19, arch D39):** a phone one release behind the server keeps reading additive model and schema steps, tolerating and preserving unknown ops, fields and union or enum members; only a breaking step stops it, with an "update needed" error that names both versions, never as damaged history. *Built (2026-11-24, arch-d40-schema9):* in `fin-core` and the server. A value one step up whose floor the reader meets is read in part; the reader keeps writing at its own version until it meets something it does not know, and from then the branch is read-only `NEWER_FORMAT {class: "additive", sinceSeq}` (owner decision 2026-11-23). Every step so far, 8 → 9 included, is breaking. The WASM client's tolerant read is not built.
- **Assets (owner decision 2026-11-19, arch D40):** a record names an asset by `(root, relative path)` and a fingerprint without mtime, never by an absolute path on the phone; the full BLAKE3 hash is required before phone footage uploads (§1.4). *Built (2026-11-24, arch-d40-schema9):* model v9's `location {root, path}` with a `fp2:` fingerprint and an optional `blake3:` `contentHash` (sub-project 4 §5.7); the upload's gate is `ASSET_HASH_MISSING`, for the upload to call once it is built.
- **Undo (owner decision 2026-11-19, arch D44):** a person's undo stack spans their devices, the phone included (§1.2); an agent's work is undone through rollback, not through the person's stack.
- **Storage and battery:** limits for offline downloads and exports must be visible to the user (space used, a cap, charging or battery state before long work).
- **Storage and sync (owner decision 2026-11-16, readiness audit D1):** each device gets its own id namespace, and logs and leases become per branch, so a phone writes its own branch offline and merges it on reconnect (§1.4) without one project-wide lease or id counter in the way. Mobile targets default to a sync folder (Network/Sync(Unknown)) for the storage kind, and the recorded storage kind is sticky. Batch U part 2 builds it (Gitea issues #214, #215 and #216); the sub-project 4 spec §2, §3.3, §3.5 and §4.1 mark what it supersedes. Until sub-project 12 has a design document, the record-format design (device tags, namespaced ids, per-branch logs and leases) is the sub-project 4 spec §4.9, decided 2026-11-18 (U2-a to U2-d). It holds the **transport rule** the push/pull RPC must follow: across folders only a branch's creating device appends to it, and others fork a child (§4.9.4). The sticky storage kind and the mobile default are built (2026-11-17, §3.5); a phone's server data still meets `SERVER_DATA_NOT_LOCAL` and sub-project 12 decides its rule. *Amended 2026-11-19 (owner, arch D55, D38):* `fin-store`'s project-folder I/O and lease go behind the `SegmentStore` and `LeaseAuthority` traits during U2 stages 2–3, with the local filesystem as the only implementation; they are the segment-store and lease-authority seams the hosted cloud binds. Built (#326): `fin_store::folder::SegmentStore` and `fin_store::lease::authority::LeaseAuthority`, each with the local filesystem as its only implementation. Design: whether the phone's push/pull RPC uses these traits, in the sub-project 12 design.
- **Placement:** the frontend UI belongs to sub-project 9. The mobile core (Rust on iOS/Android, sync, OS codec backends) becomes the new **Sub-project 12: mobile core and offline editing**, designed later. Its scope is the decisions above. It is not planned yet.

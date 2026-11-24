//! The media engine's error codes (sub-project 6 spec §17), by exit: split from
//! `output_codes.rs` (6D Task 14), which holds every other code. `output::exit_code` reads both.

/// Validation (exit 3): what a media file is, or a request about one the server refuses.
pub(super) const MEDIA_VALIDATION_CODES: &[&str] = &[
    // A media file `fin-container` refuses (sub-project 6 spec §17), beside
    // UNSUPPORTED_CONTAINER: what the file is, not how the request was made.
    "UNSUPPORTED_TRANSFORM",
    "MEDIA_CORRUPT",
    "MEDIA_LIMIT",
    // An SVG the sanitiser refuses, or whose `media.svgCheck` crashed, hung or ran out of
    // memory (6D Decision 13), at `asset.probe`.
    "SVG_UNSAFE",
    "SVG_INVALID",
    // A Lottie template whose `media.templateCheck` failed: thorvg refused it, or it crashed,
    // hung or ran out of memory (6D Decisions 17 and 27), at `asset.probe` and at commit.
    "TEMPLATE_INVALID",
    // An asset's content changed between a request and the job that serves it (6B-1 Task 11:
    // `media.probeDeep`'s fingerprint check).
    "ASSET_CHANGED",
    // A location naming a library or linked folder this server has no folder for (arch D40,
    // plan arch-schema9 Task 7): offline until mapped under that id, or relinked by fingerprint.
    "ASSET_ROOT_UNMAPPED",
    // The gate before an asset leaves this machine (arch D40, plan arch-schema9 Task 11): a bundle
    // export or a cloud upload of assets whose whole hash is not recorded yet (`details.assets`).
    "ASSET_HASH_MISSING",
    // A look's or export's destination is not writable or lies inside `.finisher/` or
    // `assets/` (spec §17): the request names it.
    "EXPORT_DESTINATION",
    // What an export refuses (6E Task 14, Decision 9): an original missing, a layer, a caption,
    // a matte, a LUT, a template it cannot draw (`TEMPLATE_INVALID`, above), a rev the store can no longer read, a format
    // template that does not parse, an audio effect the mixer does not know.
    "ORIGINALS_MISSING",
    "CAPTIONS_UNMEASURED",
    "MATTE_MISSING",
    "LUT_INVALID",
    "LAYER_UNAVAILABLE",
    "REV_UNAVAILABLE",
    "FORMAT_TEMPLATE_INVALID",
    "AUDIO_EFFECT_UNAVAILABLE",
];

/// Unavailable (exit 5): the machine or a job could not do it now.
pub(super) const MEDIA_UNAVAILABLE_CODES: &[&str] = &[
    // No container-parse permit freed within its wait (audit-p review S3): other probes hold
    // them, or a stalled volume does; retry (`details.permits`, `waitedMs`, `path`).
    "MEDIA_BUSY",
    // The compositor's GPU (sub-project 6 spec §17): no adapter, not even a software one; the
    // device was lost; an allocation failed. 5C retries the last two on a fresh worker.
    "GPU_UNAVAILABLE",
    "GPU_DEVICE_LOST",
    "GPU_OUT_OF_MEMORY",
    // No decoder for an asset's codec, profile or bit depth on this machine (spec §17;
    // `fin asset reprobe --deep`, 6B-1 Task 11): `details.codec`, `failure`.
    "CODEC_UNAVAILABLE",
    // An encoder stopped producing output twice in one job, or with no other encoder left
    // (6B-1 plan Decision 20): `details.backend`, `details.adapter` (numeric ids or null).
    "ENCODER_HUNG",
    // A hardware decoder (D3D11VA) stopped answering twice in one job, or with no other decoder
    // left (6B-2 plan Decision 9): `details.backend`, `details.adapter`. A removed device
    // (`GPU_UNAVAILABLE {reason: deviceRemoved}`) or a GPU that never finished the backend's own
    // wait (`GPU_UNAVAILABLE {reason: stalled, stalledMs}`) from the decoder is handled by its
    // session as a hang.
    "DECODER_HUNG",
    // The media cache could not take or keep an entry (6B-1 plan Decision 12): its volume is
    // full (`details.reason: full`, `freeBytes`, `neededBytes`; the job fails without a retry),
    // or its directory or index failed (`reason: io | index`).
    "CACHE_IO",
    // The proxy a consumer needs is being made (6B-1 Task 14): `details.asset`, `tier`, `job`.
    "PROXY_UNAVAILABLE",
    // A job's mapped file failed `fin-shm`'s checks (a link, a hard link, a special file, a
    // size against its ring header or cap, a truncation while read; sub-project 6 spec §17):
    // the job failed, not the request.
    "SHM_REFUSED",
    // An SVG's `media.svgCheck` could not run (6D Task 14: no media worker, the queue full,
    // cancelled, a staging failure), at `asset.probe`: `details.reason`; retry later.
    "SVG_UNCHECKED",
    // A Lottie template's `media.templateCheck` could not run (6D Decision 27: no media worker,
    // the queue full, cancelled, the wait out), at `asset.probe` or at commit: retry later.
    "TEMPLATE_UNCHECKED",
    // 6E Task 14: no encoder here serves an export's template (fix: the codec plugin, or
    // `av1-web`), and an export's encode or verification failed.
    "EXPORT_TEMPLATE_UNSUPPORTED",
    "ENCODE_FAILED",
    // No matte producer runs on this server (6D Task 17, `media.matte.encode`): sub-project 8's
    // plugins bring them; a test-hooks build has its own.
    "MATTE_PRODUCER_UNAVAILABLE",
];

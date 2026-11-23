# arch-327-input-gate

## Goal
#327 Task 1 (plan 2026-11-23-arch-job-inputs.md): record the job-input design, ratchet host
paths in media job types, write Task 6's relocation gate now (Step 1.6), ignored.

## Status
- `fin-media` `tests/no_host_paths.rs`: WORKER_KNOWN 12 (6 inputs, 6 answers), HOST_ONLY 2.
- Specs: cp §6.4, media §3.1, §3.2, §4.2, arch §5 materialiser row ("designed, #327").
- `fin-workers` `tests/media_relocate.rs`: 7 cases, `#[ignore = "#327: passes after batch B"]`.
- Not reachable by the ratchet walk: the waveform's `in/pcm.json` (private `PcmRef` in
  fin-workers `media/wave.rs`), `start.job.extra.reads` (TS), fin-jobs `FileGrant`/`Dirs`.

## Next step
- Review (Codex) of the test and the design notes (Step 1.5); then land batch A.

## Blockers/questions
- Gate cases that today's API cannot express: a render reads no proxy or pcm48 and draws no
  caption (LAYER_UNAVAILABLE notYet); replay runs look/render only, so pcm48 is a listen over
  the envelope. Task 6 extends the render case when its kind gains them.

## Last verification
- Failures with --ignored (each because today's manifest holds the first root's paths):
  look: replay PLAN_MISMATCH (font file gone at its first-root path); render: ORIGINALS_MISSING
  outsideReplay; listen: (0 cache, 0 decoded) + MissingSource; link: reason outsideReplay not
  link; missing input: outsideReplay not notFound; stale binding: PLAN_MISMATCH (font by
  first-root path); names check: in/snapshot.json, in/manifest.json.
- no_host_paths 2/2 pass; media_relocate 0 run, 7 ignored; clippy fin-media fin-workers clean.
- gates 45/50: js-licenses, generated-types, typecheck, envelopes need node_modules (none in
  this worktree); clippy-config fails on integration (#549).

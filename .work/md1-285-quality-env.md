# md1-285-quality-env

## Goal
#285 (#391, #392, #393): key encoder-quality verdicts by a worker-side `envId` digest (encoder
adapter's full UMD driver version + OS build with UBR); the worker backstop recomputes it.

## Status
- fin-media: `env_id`/`umd_version`, `envId` on EncoderCaps/EncoderCheck/QualifiedEncoder,
  QUALITY_CHECK_VERSION 3, chooser copies it.
- fin-codecs: new `quality_env` module (Windows FFI in its `win` submodule); probe rows carry it.
- fin-workers: `qualified_only` stale checkVersion/adapter/environment; check records envId.
- finisherd: key `{backend, codec, adapter, env, checkVersion}`, FORMAT 2, record needs the
  row's envId, requalify re-probes first.

## Next step
- Regenerate TS types; run the targeted checks; commit; push.
- Owner: sp6 spec line 335 (§ 6E Tasks 30–32 as built) still says "keyed by encoder, adapter,
  driver, OS build"; not edited (home/md1-226 changes that spec file).
- Owner: fin-codecs lib.rs unsafe list should name `quality_env.rs` (Windows `win` module);
  not edited (L3 owns lib.rs, home/sp6b2-w).

## Blockers/questions
- Windows registry/DXGI/mfplat reads are type- and clippy-checked against windows 0.62.2
  for x86_64-pc-windows-gnu in a scratch crate only; never run on Windows.

## Last verification
- cargo test -p fin-media: 241 passed.

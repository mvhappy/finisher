# l4-224-preflight (#224 owner decision 2026-11-26: refuse before the job)

## Goal
Batch media jobs whose sources' sample tables need more memory than the job's rule allows on
this host fail before spawn: MEDIA_LIMIT {limit: memory, needed, allowed} with needed vs allowed.

## Status
- Engine: KindSpec.memoryCheck, runner memoryRefusal, attempt-flow refuses (cause memory, deterministic).
- Estimate: media/table-memory.ts (constants from fin-probe worker_memory, base 512 MiB).
- Kinds: proxy, thumbs, frames, probeDeep, pcm, waveform, listen, render; submitters pass host.tables.

## Next step
- Run test/media-table-memory.test.ts and the touched media/jobs suites (needs the fin-node test build).

## Blockers/questions
- media.look not covered (sources chosen in prepare; reads proxies): report to owner.

## Last verification
- apps/finisherd tsc (src+test): clean. Spec MEDIAIO-2 note updated.

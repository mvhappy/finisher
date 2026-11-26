# l4-224-preflight (#224 owner decision 2026-11-26: refuse before the job)

## Goal
Batch media jobs whose sources' sample tables need more memory than the job's rule allows on
this host fail before spawn: MEDIA_LIMIT {limit: memory, needed, allowed} with needed vs allowed.

## Status
- Engine: KindSpec.memoryCheck, runner memoryRefusal, attempt-flow refuses (cause memory, deterministic).
- Estimate: media/table-memory.ts (constants from fin-probe worker_memory, base 512 MiB).
- Kinds: proxy, thumbs, frames, probeDeep, pcm, waveform, listen, render; submitters pass host.tables.

## Next step
- Owner review; merge into sp4c-edit-breadth (not done here).

## Blockers/questions
- media.look not covered (sources chosen in prepare; reads proxies): report to owner.

## Last verification
- vitest (fin-node test build): media-table-memory + 11 media suites + test/jobs: 42 files, 572 tests, all pass after fixing a stale probeDeep 64 GiB assertion.
- apps/finisherd tsc clean; cargo clippy -p fin-probe --all-targets -D warnings clean.
- release fin-probe worker_memory: per-track peaks/held confirmed (constants' source).

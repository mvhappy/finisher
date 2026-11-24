# fu-674-unmapped-library

Goal: #674 — a library-file job on an unmapped library fails its item `FILE_NOT_FOUND {library, reason: unmapped, fix}`; the stage row is `failed` (spends an attempt), not rescanned (owner decision 2026-11-24).

Status: done on the branch; handed back for review and merge into sp4c-edit-breadth (not merged here).

Next step: review; merge into sp4c-edit-breadth; close #674 citing the merge commit.

Blockers/questions:
- A row that used its 3 attempts while unmapped stays failed for good: no RPC resets a failed stage row (only a stage version bump does). Owner call whether mapping a library should reset its `FILE_NOT_FOUND {unmapped}` rows.

Last verification (2026-11-24): fin-workers bound unit, media_proxy, media_pcm; vitest stage-outcome + stages (27/27); clippy -D warnings fin-workers/fin-library; fmt; typecheck, file-size, error-ledger, test-hooks, generated-types gates.

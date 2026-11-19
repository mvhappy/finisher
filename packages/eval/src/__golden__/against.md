# Eval report run-b

Against: run-a
Variants: claude = claudeCode:default · codex = codex:default

## Totals

- **claude**: 2 passed, 1 failed, 1 infra of 4 tasks · 6 sessions · model calls 36, tool calls 90, tokens 213.0k, wall 5m31s
- **codex**: 3 passed, 1 failed, 0 infra of 4 tasks · 4 sessions · model calls 96, tool calls 230, tokens 797.5k, wall 24m35s

## Results

| Task | CLI | Result | Earlier (run-a) | Word F1 | Model | Tools | fin errors | Retries | Undos | Tokens | Wall | Stop |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| title-card | claude | pass | pass | 1.00 | 12 | 30 | — | 0 | 0 | 41.0k | 59.0s | — |
| title-card | codex | pass | FAIL → fixed | — | 12 | 30 | — | 0 | 0 | 39.5k | 50.0s | — |
| crossfade-all | claude | FAIL | pass → broke | — | 12 | 30 | ITEM_NOT_FOUND×2, TRACK_LOCKED×1 | 1 | 0 | 120.0k | 3m10s | — |
| crossfade-all | codex | FAIL | FAIL | — | 12 | 30 | — | 0 | 1 | 95.0k | 2m35s | — |
| mute-range | claude | infra (2 tries) | pass | — | 0 | 0 | — | 0 | 0 | 0 | 2.5s | PROVIDER_UNAVAILABLE |
| mute-range | codex | pass | pass | — | 60 | 140 | — | 0 | 0 | 612.0k | 20m00s | modelCallCap |
| undo-wrong-edit | claude | pass (try 2) | pass | — | 12 | 30 | — | 0 | 0 | 52.0k | 1m15s | — |
| undo-wrong-edit | codex | pass | pass | — | 12 | 30 | — | 0 | 0 | 51.0k | 1m10s | — |

## Failures

### crossfade-all · claude

Catches: Applying one op to every match, not just the first.

- ✗ cuts: 3 of 4 cuts have a 12-frame transition
- ✗ no-extra (optional): an unrelated edit changed item c9

### crossfade-all · codex

Catches: Applying one op to every match, not just the first.

- ✗ cuts: 3 of 4 cuts have a 12-frame transition

## Ambiguous

- title-card · codex: differs from the earlier run: FAIL → pass
- crossfade-all · claude: differs from the earlier run: pass → FAIL
- mute-range · claude: infra (PROVIDER_UNAVAILABLE) after 2 tries
- mute-range · codex: stopped by modelCallCap

Repeat once more, per CLI:
- `pnpm eval run --repeat run-b --cli codex --only title-card mute-range`
- `pnpm eval run --repeat run-b --cli claude --only crossfade-all mute-range`

## Skipped

- libri-keep-passage: needs 8C

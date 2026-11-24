# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's output shapes,
items 1, 3, 4, 5, 7, 18–31, and the output conventions as a check; every allow-list entry
fixed (78 key-type keys renamed where two meanings share a name), except the rpc-scoped
sessionId/child of stored agent records.

## Status
- Done and tested: first cut (items 3, 4, 5, 7, 21, 22, 23, 26, 27, 28, 30, kind tags, UnixMs),
  items 1, 24, 25, 29 (all but agent rollback), timestamps (edgePosition), fin context reshaped.
- fin-outputs findings left: 60 OUTPUT_KEY_TYPE, union tag registry.refresh (item 31),
  warning agent.rollback; rpc findings not yet recounted.

## Next step
- Key renames per the rules: count beside a list is `<list>Total`; an id vs an object: rename
  the rarer meaning (`projectId`/`libraryId` refs, review `item` object -> `review`, plugin
  object -> `installed`, …); trusted.{root,…} -> rootVersion…; help map texts.
- Empty the allow-list of fixed entries; skill texts, guide topics, renderers; agent spec §11.2.

## Blockers/questions
- Off limits until d51-t3-typed-errors lands: rollback.ts (warning), media/{thumbs,pcm,proxy}.ts
  (items 19, 20), look/listen/render RPC `job`, registries.ts (item 31 tag), contracts jobs.ts
  (job rights keys), arch spec (D39 note), fin-errors (job cancel of an ended job).
- Design question: scalar-or-list values ("all"|[...] rights, "*"|[...] whoami, library kinds,
  scan.poll "demand"|n) have two types under one key.

## Last verification
- cargo test -p fin (FIN_REQUIRE_SERVER=1): pass but rpc_contract replay (base, D41 `since`).
- vitest library, diagnostics, plugins-registries, agent-context, agent-note: pass.

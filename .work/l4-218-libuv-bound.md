# l4-218-libuv-bound

## Goal
#218 NODE-10: one shared limiter (budget, deadlines, stuck mounts) for every fs call on an
original path in finisherd; fin-probe's permit lets go of a holder stalled past its hold.

## Status
- Done: gate hold; `media/original-fs.ts`; routed svg-check, template-check, materialiser
  grants (media.thumbs et al.), media.proxy library reads, probe.ts, workerBackedProbe (pcm,
  proxy, frames), hash-fill, legacy-relink, vetted, frames stat; specs 4/5/6 updated.
- Open (not routed): asset-url (own slots/hung registry), svg-verdict, svg-faces, font-url,
  frames-entry, linked-folders; native plan calls (media*Plan, materialiseMediaInputs,
  originalMatches, render facts); handle reads after open (only the open is bounded).

## Next step
Run affected vitest files after the fin-node build; fix fallout; clippy fin-probe.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-probe (probe_stalled, probe_busy, probe_memory): pass.
- tsc finisherd: clean. media-original-fs.test.ts: 6 pass. Callers test: pending build.

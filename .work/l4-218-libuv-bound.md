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
Coordinator: review; decide whether the open callers above land here or in a later branch.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-probe (probe_stalled, probe_busy, probe_memory): pass.
- cargo clippy -p fin-probe --all-targets -D warnings: clean.
- tsc finisherd: clean. vitest, 24 affected files (limiter, callers, svg/template checks,
  materialiser, proxy, thumbs, probes, hash-fill, relink, frames, pcm): 442 pass.

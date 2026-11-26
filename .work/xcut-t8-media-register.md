# xcut-t8-media-register

Goal: #230 plan Task 8, each media kind registers itself; `media.register.ts` orders them.

Status: done; pin and refactor committed. Not merged into sp4c-edit-breadth (the lead merges).

Next step: review, then merge into sp4c-edit-breadth.

Blockers/questions:
- l4-778-export-check edits `registerMediaKinds` in `media.look.ts`: its merge moves `media.exportCheck` into a `register` in `media.exportCheck.ts` (after `probe.register` in `media.register.ts`), passes `mediaProbes` in `media.render.ts`'s `register`, and adds a fin-media descriptor (Task 7 gate).

Last verification: tsc (finisherd) clean; vitest media-kinds-pin, media-look, template-size-wait, preview-frames, media-look-kind, media-render-kind 111/111 passed; pnpm gates 57/57.

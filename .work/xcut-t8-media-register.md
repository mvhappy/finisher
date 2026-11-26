# xcut-t8-media-register

Goal: #230 plan Task 8, each media kind registers itself; `media.register.ts` orders them.

Status: review fixes done (forwarded-deps pins, shaderCache/svgCheck alone, plan As built). Not merged into sp4c-edit-breadth (the lead merges).

Next step: land into sp4c-edit-breadth; post the l4-778 recipe below on its issue.

Blockers/questions:
- l4-778-export-check merge recipe (after this lands):
  1. `media.look.ts`: take ours in both hunks.
  2. `media.exportCheck.ts`: add `import type { MediaKindRegister } from "./media.look.ts";` and, at the end, `export const register: MediaKindRegister = (registry) => registry.registerKind(mediaExportCheckKind());`.
  3. `media.register.ts`: `import * as exportCheck from "./media.exportCheck.ts";`, call `exportCheck.register(registry, deps);` after `probe.register`.
  4. `media.render.ts` `renderKindDeps` (load-bearing): add `...(deps.mediaProbes === undefined ? {} : { mediaProbes: deps.mediaProbes })` to the returned object. Without it tsc fails in `media-kinds-pin.test.ts` (`render_kind_deps_pin`'s type check).
  5. `media-kinds-pin.test.ts`: `"media.exportCheck@1"` after `"media.probe@1"` in `base`; `mediaProbes: every.mediaProbes` in `render_kind_deps_pin`'s strict expectation.
  6. `media-export-check.test.ts:18`: import `registerMediaKinds` from `../src/jobs/kinds/media.register.ts`.
  7. `pnpm regen --merge`.

Last verification: tsc (finisherd) clean; vitest 24 files (the 23 Task 8 touched + template-size-wait) 483 passed, 8 skipped; pnpm gates 57/57.

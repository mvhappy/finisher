// The export preflight and the first-party format templates (6E Task 8a) over
// crates/fin-node/src/media/render_facts.rs.
import { native, sync } from "./native.js";

/** The preflight's report over the facts; see `media-export.d.ts`. */
export function exportPreflight(facts) {
  return JSON.parse(sync(() => native.exportPreflight(JSON.stringify(facts))));
}

/** The first-party format templates; see `media-export.d.ts`. */
export function templateList() {
  return JSON.parse(sync(() => native.templateList()));
}

/** The first-party template `name`, or `null`; see `media-export.d.ts`. */
export function templateFind(name) {
  const t = sync(() => native.templateFind(name));
  return t == null ? null : JSON.parse(t);
}

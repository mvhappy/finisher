// A vitest reporter for the land check's vitest step (scripts/land-vitest.mjs, #1107): appends
// `pid <n>` (vitest's main process) once, then `start <file>` and `end <file>` to
// $LAND_VITEST_PROGRESS as each test file starts and ends, so a
// run that dies before writing its JSON report still says which files were running then. Vitest
// reports a file's start once it is collected, in batches: a file still importing may not show
// yet. A write that fails (a full disk) turns the progress off; the run's verdict never depends on it.
import { appendFileSync } from "node:fs";

export default class LandVitestProgress {
  #file = process.env.LAND_VITEST_PROGRESS;

  #line(kind, m) {
    if (!this.#file) return;
    try {
      appendFileSync(this.#file, `${kind} ${m.relativeModuleId ?? m.moduleId}\n`);
    } catch {
      this.#file = undefined;
    }
  }

  onInit() {
    if (!this.#file) return;
    try {
      appendFileSync(this.#file, `pid ${process.pid}\n`);
    } catch {
      this.#file = undefined;
    }
  }

  onTestModuleStart(m) {
    this.#line("start", m);
  }

  onTestModuleEnd(m) {
    this.#line("end", m);
  }
}

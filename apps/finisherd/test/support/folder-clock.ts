// The rule folders' clock held still (`path-folders.ts` `useFolderClock`, #983): a decision's wait
// for a rule folder ends when its resolution answers, never by time, under any load. #741 held
// the request probes' clock so; #530 replaced the probes with this wait, on the system clock.
import { afterEach, beforeEach } from "vitest";
import { type FolderClock, useFolderClock } from "../../src/agent/path-folders.ts";

/** A clock that stands at `at` and whose timers never fire. */
export const heldFolderClock = (at: number): FolderClock => ({ now: () => at, after: () => () => undefined });

/** Holds the rule folders' clock (`heldFolderClock`) in every test of the file or `describe` that calls it, restored after each. */
export function holdFolderClock(): void {
  let restore: (() => void) | undefined;
  beforeEach(() => {
    restore = useFolderClock(heldFolderClock(Date.now()));
  });
  afterEach(() => {
    restore?.();
    restore = undefined;
  });
}

// The plugin UI calls' budgets (plan 8K Task 9; first-class spec §6.4): `ui.state.set` at most
// `STATE_SET_PER_SECOND` a second per plugin surface; `ui.notify` and `ui.reveal` (the host call
// and the `plugin.ui.reveal` RPC alike) share one budget per plugin, `NOTICE_PER_10S` per 10 s
// and `NOTICE_PER_MINUTE` a minute. Each window slides. A call over budget is dropped and
// counted (`dropped`), and its caller is told when the oldest call in the way leaves the window
// (`retryAfterMs`). A check takes the budget in the same synchronous step, so concurrent calls
// never both pass; a call may `peek` first, before its costly checks (a call refused there is
// dropped and counted the same, a call that fits takes nothing yet). Kept in memory only.

/** `ui.state.set` calls a second, per surface (`fin_plugin_api::protocol::ui_calls`). */
export const STATE_SET_PER_SECOND = 4;
/** `ui.notify` and `ui.reveal` calls per 10 s, per plugin. */
export const NOTICE_PER_10S = 1;
/** `ui.notify` and `ui.reveal` calls a minute, per plugin. */
export const NOTICE_PER_MINUTE = 6;

interface Window {
  readonly ms: number;
  readonly max: number;
}

const STATE_SET: readonly Window[] = [{ ms: 1000, max: STATE_SET_PER_SECOND }];
const NOTICE: readonly Window[] = [
  { ms: 10_000, max: NOTICE_PER_10S },
  { ms: 60_000, max: NOTICE_PER_MINUTE },
];

export interface UiBudgets {
  /** Takes one of `plugin`'s `surface` state sets; the wait before the next one may pass when over budget. */
  stateSet(plugin: string, surface: string): number | undefined;
  /** Takes one of `plugin`'s notices (a toast or a reveal); the wait when over budget. `peek`: takes nothing when it fits. */
  notice(plugin: string, peek?: boolean): number | undefined;
  /** How many of `plugin`'s calls were dropped over budget. */
  dropped(plugin: string): number;
}

export function makeUiBudgets(o: { readonly clock?: () => number } = {}): UiBudgets {
  const clock = o.clock ?? Date.now;
  /** Per key, the times of the calls taken within the longest window, oldest first. */
  const taken = new Map<string, number[]>();
  const drops = new Map<string, number>();

  const take = (plugin: string, key: string, windows: readonly Window[], peek = false): number | undefined => {
    const now = clock();
    const longest = Math.max(...windows.map((w) => w.ms));
    const times = (taken.get(key) ?? []).filter((t) => t > now - longest);
    let wait = 0;
    for (const w of windows) {
      const inside = times.filter((t) => t > now - w.ms);
      // The call that must leave for one more to fit.
      if (inside.length >= w.max) wait = Math.max(wait, inside[inside.length - w.max]! + w.ms - now);
    }
    if (wait > 0) {
      if (times.length === 0) taken.delete(key);
      else taken.set(key, times);
      drops.set(plugin, (drops.get(plugin) ?? 0) + 1);
      return wait;
    }
    if (!peek) times.push(now);
    if (times.length === 0) taken.delete(key);
    else taken.set(key, times);
    return undefined;
  };

  return {
    stateSet: (plugin, surface) => take(plugin, JSON.stringify(["state", plugin, surface]), STATE_SET),
    notice: (plugin, peek) => take(plugin, JSON.stringify(["notice", plugin]), NOTICE, peek === true),
    dropped: (plugin) => drops.get(plugin) ?? 0,
  };
}

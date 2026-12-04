// Codex's own sandbox on the session's record (plan 7E Task 9S, auto-modes plan §3.2, AM-1, AM-8,
// Q-W). Pure; the session's mapper (Task 10) calls these.
//
// - **Windows** (Q-W, owner, 2026-11-18): Codex runs its commands in its own Windows sandbox, as
//   the plain CLI does. Finisher offers no setup flow and pins no implementation; it only
//   surfaces Codex's two notifications, `windowsSandbox/setupCompleted` and
//   `windows/worldWritableWarning`, as `notice {codexWindowsSandbox}` with their details capped.
//   Nothing is stored or acted on beyond the notice.
// - **Per instance** (AM-1, AM-8): the mode the instance runs in (`notice {permissionMode}`), and
//   AM-8's fallback when the probe found Codex's sandbox cannot start or blocks `fin`
//   (`notice {codexSandbox: "unavailable" | "blocksFin"}`), so a transcript shows which regime
//   decided its calls.
import type { ProviderEvent } from "@finisher/contracts";
import type { CodexMode, CodexProbe } from "./probe-types.ts";
import type { ServerNotification } from "./rpc.ts";

/** Longest text kept from Codex's notice (an error, a path). */
const TEXT_CAP = 1024;
const PATH_CAP = 512;
/** Sample paths kept from a world-writable warning. */
const PATHS_CAP = 10;

const cap = (s: string, n: number): string => (s.length > n ? s.slice(0, n) : s);

/** Codex's Windows sandbox notifications as `notice {codexWindowsSandbox}`; anything else, none. */
export function codexSandboxNotices(n: ServerNotification): ProviderEvent[] {
  if (n.method === "windowsSandbox/setupCompleted") {
    const p = n.params;
    const details = { event: "setupCompleted", mode: String(p.mode), success: p.success, error: typeof p.error === "string" ? cap(p.error, TEXT_CAP) : null };
    return [{ type: "notice", name: "codexWindowsSandbox", details }];
  }
  if (n.method === "windows/worldWritableWarning") {
    const p = n.params;
    const details = { event: "worldWritableWarning", samplePaths: p.samplePaths.slice(0, PATHS_CAP).map((x) => cap(x, PATH_CAP)), extraCount: p.extraCount, failedScan: p.failedScan };
    return [{ type: "notice", name: "codexWindowsSandbox", details }];
  }
  return [];
}

/**
 * `notice {untestedVersion}` for a Codex whose protocol adds to the tested one's (#874,
 * `drift.ts`), naming what it adds, the first time each version starts on this server (one source
 * per adapter); none later.
 */
export function codexUntestedNotices(): (version: string, pinned: string, added?: readonly string[]) => ProviderEvent[] {
  const seen = new Set<string>();
  return (version, pinned, added = []) => {
    if (seen.has(version)) return [];
    seen.add(version);
    return [{ type: "notice", name: "untestedVersion", details: { harness: "codex", version, tested: pinned, added: [...added] } }];
  };
}

/** The notices one instance starts with: its mode, and AM-8's fallback where it applies. */
export function codexInstanceNotices(i: { readonly mode: CodexMode; readonly codexSandbox: CodexProbe["codexSandbox"] }): ProviderEvent[] {
  const out: ProviderEvent[] = [{ type: "notice", name: "permissionMode", details: { harness: "codex", mode: i.mode } }];
  if (i.codexSandbox === "unavailable" || i.codexSandbox === "blocksFin") out.push({ type: "notice", name: "codexSandbox", details: { harness: "codex", status: i.codexSandbox } });
  return out;
}

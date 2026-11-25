// Errors the model sees name no host path (Windows follow-up 2026-11-14; arch §21.1 `scrubbed`): a
// Node error's message names the files it touched (`fin`'s path, the workspace's, server data),
// so an error that is not a `FinError` reaches a session by its code only.
import { FinError } from "@finisher/contracts";
import { finError, finErrorRaw } from "../../errors.ts";

/**
 * What an error says without its message: its `code` as `cause` (a child's numeric exit code as
 * `cause: "exit"` with `exitCode`), its `syscall`, else its class name.
 */
export function causeOf(e: unknown): { cause: string; syscall?: string; name?: string; exitCode?: number } {
  const { code, syscall } = typeof e === "object" && e !== null ? (e as { code?: unknown; syscall?: unknown }) : {};
  if (typeof code === "number") return { cause: "exit", exitCode: code };
  return {
    cause: typeof code === "string" ? code : "unknown",
    ...(typeof syscall === "string" ? { syscall } : {}),
    ...(typeof code === "string" ? {} : { name: e instanceof Error ? e.name : typeof e }),
  };
}

/** `e` as a session may see it: a `FinError` as is, anything else `<code>` with `<what> failed: <cause> (<syscall>)` and `causeOf`. */
export function pathFree(what: string, e: unknown, code = "INTERNAL"): FinError {
  if (e instanceof FinError) return e;
  const c = causeOf(e);
  return finErrorRaw(code, `${what} failed: ${c.cause}${c.syscall === undefined ? "" : ` (${c.syscall})`}`, c);
}

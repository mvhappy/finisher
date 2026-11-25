// Maps fin-node rejections (JS `Error` with `code`/`details`/`fix`) to the wire `FinError`.
import { type DetailsArgs, type ErrorCode, FinError } from "@finisher/contracts";
import { Effect } from "effect";

/**
 * Only errors tagged by `@finisher/fin-node` (`finNode === true`) keep their code: those are
 * the stable fin-core/fin-store codes. Anything else — Node (`ENOENT`), SQLite
 * (`ERR_SQLITE_*`), bugs — becomes `INTERNAL`, with the original code in `details.cause`.
 */
export function toFinError(e: unknown): FinError {
  if (e instanceof FinError) return e;
  if (e instanceof Error) {
    const { code, details, fix, finNode } = e as Error & { code?: unknown; details?: unknown; fix?: unknown; finNode?: unknown };
    if (finNode === true && typeof code === "string") {
      return new FinError({
        code,
        message: e.message,
        details: details ?? {},
        ...(typeof fix === "string" ? { fix } : {}),
      });
    }
    return new FinError({
      code: "INTERNAL",
      message: e.message,
      details: { name: e.name, ...(code === undefined ? {} : { cause: String(code) }) },
    });
  }
  return new FinError({ code: "INTERNAL", message: String(e), details: {} });
}

/** Runs a promise-returning engine call, mapping every rejection through `toFinError`. */
export function attempt<A>(f: () => Promise<A>): Effect.Effect<A, FinError> {
  return Effect.tryPromise({ try: f, catch: toFinError });
}

/** Parses a JSON string returned by fin-node; malformed output is an `INTERNAL` error. */
export function attemptJson<A>(f: () => Promise<string>): Effect.Effect<A, FinError> {
  return attempt(async () => JSON.parse(await f()) as A);
}

/**
 * An error of a catalogue code (arch D51, #323): its details are the code's catalogue type,
 * optional where that type admits `{}` (every untyped code). A code not known statically (one
 * relayed from elsewhere, a plugin's) goes through `finErrorRaw`.
 */
export function finError<C extends ErrorCode>(code: C, message: string, ...[details, fix]: DetailsArgs<C>): FinError {
  return finErrorRaw(code, message, details, fix);
}

/** An error whose code is only known at run time (relayed, re-raised, a plugin's): unchecked here. */
export function finErrorRaw(code: string, message: string, details: unknown = {}, fix?: string): FinError {
  return new FinError({ code, message, details, ...(fix === undefined ? {} : { fix }) });
}

/**
 * True when an engine can no longer be used: a panic (fin-node's `INTERNAL` with
 * `details.panicked`) or `ENGINE_CLOSED {reason: panicked}` after one. Any other `INTERNAL` (a
 * bad argument, an answer that does not parse, a non-finite eval) is the call's alone: the
 * engine and its subscribers stay (NODE-1).
 */
export function isEngineDead(e: FinError): boolean {
  const details = e.details as { reason?: unknown; panicked?: unknown } | null | undefined;
  if (e.code === "INTERNAL") return details?.panicked === true;
  return e.code === "ENGINE_CLOSED" && details?.reason === "panicked";
}

/** What a closed engine answers every call (`ENGINE_CLOSED {reason: closed}`). */
export function closedUnder(e: FinError): boolean {
  return e.code === "ENGINE_CLOSED" && (e.details as { reason?: unknown } | null | undefined)?.reason === "closed";
}

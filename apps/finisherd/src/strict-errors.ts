// Writers are strict, in tests (arch D51, #323 Task 3): the errors a frame carries, wherever they
// sit (a request's failure, a stream's, a job row's `FinErrorData`, a node's or event's error, a
// warning), checked against the error catalogue. `protocol.ts` `strictFrame` runs it on every
// frame it encodes when `FIN_STRICT_ERRORS=1`, and `strictAnswer` on every body the HTTP front
// (`http/front.ts`) and the media route (`media/http.ts`) send (#705); production never does (an
// error is sent as raised).
// The wire class (#323 Task 3b): `wireJson` is how every frame and HTTP body becomes text, in
// production too, and stamps each error the walk would find (except a `warnings` list's
// entries) with its catalogue row's `class`, after the strict check. Only the text carries it:
// what the server stores (a job row, the journal) never does.
import { checkDetails } from "@finisher/contracts";
import { ERROR_CLASS } from "@finisher/contracts/errors";

/** An error whose details its code's catalogue row refuses: where it sits in the frame, and why. */
export interface Refusal {
  readonly code: string;
  readonly path: string;
  readonly reason: string;
}

const CODE = /^[A-Z][A-Z0-9_]*$/;

/** Whether `o` is an error as the walk sees one: a `code` of the code grammar, a string `message`. */
const isError = (o: Record<string, unknown>): boolean => typeof o.code === "string" && typeof o.message === "string" && CODE.test(o.code);

/**
 * Every error in `value` whose details its code's row refuses (`checkDetails`), or whose code has
 * no row at all (#100, #669: every code sent has one, so none falls back to `internal` unseen).
 * An error is an object with a `code` of the code grammar and a string `message`, a warning's
 * too; missing details are `{}`.
 */
export function refusedErrors(value: unknown, path = "$", out: Refusal[] = []): Refusal[] {
  if (Array.isArray(value)) {
    value.forEach((v, i) => refusedErrors(v, `${path}[${i}]`, out));
    return out;
  }
  if (typeof value !== "object" || value === null) return out;
  const o = value as Record<string, unknown>;
  if (isError(o) && !Object.hasOwn(ERROR_CLASS, o.code as string)) {
    out.push({ code: o.code as string, path: `${path}.code`, reason: NO_ROW });
  } else if (isError(o)) {
    const reason = checkDetails(o.code as string, Object.hasOwn(o, "details") ? o.details : {});
    if (reason !== undefined) out.push({ code: o.code as string, path: `${path}.details`, reason });
  }
  for (const [k, v] of Object.entries(o)) refusedErrors(v, `${path}.${k}`, out);
  return out;
}

/** The reason of a refusal whose code has no catalogue row. */
const NO_ROW = "the code has no catalogue row (add one in crates/fin-errors/src/codes/)";

/** The log line and the `INTERNAL` message of strict mode's refusals (the RPC and HTTP paths alike). */
export function refusalTexts(refused: ReadonlyArray<Refusal>): { readonly log: string; readonly message: string } {
  const text = refused.map((r) => `${r.code} at ${r.path}: ${r.reason}`).join("; ");
  const noRow = refused.filter((r) => r.reason === NO_ROW).length;
  const what =
    noRow === refused.length
      ? "an error's code has no catalogue row"
      : noRow === 0
        ? "an error's details are not what its catalogue row declares"
        : "errors are not what the error catalogue declares (a code with no row, or details its row refuses)";
  return { log: `finisherd: FIN_STRICT_ERRORS: ${text}\n`, message: `${what} (FIN_STRICT_ERRORS): ${text}` };
}

/** What an HTTP answer is to `strictAnswer`: its status, body and own headers. */
export interface StrictHttpAnswer {
  readonly status: number;
  readonly body?: unknown;
  readonly headers?: Readonly<Record<string, string>>;
}

/**
 * An HTTP answer as strict mode sends it (#705; tests only): unchanged when every error in its
 * body carries details its code's catalogue row takes; else each refusal is logged (`log`) and
 * the answer becomes a 500 `INTERNAL` naming the code, the path and the reason (`details.strict`,
 * as `strictFrame`'s), without the route's own headers.
 */
export function strictAnswer<A extends StrictHttpAnswer>(answer: A, log: (line: string) => void = (l) => void process.stderr.write(l)): A | StrictHttpAnswer {
  const refused = refusedErrors(answer.body);
  if (refused.length === 0) return answer;
  const texts = refusalTexts(refused);
  log(texts.log);
  return { status: 500, body: { error: { code: "INTERNAL", message: texts.message, details: { strict: refused } } } };
}

/**
 * Could `text` (`JSON.stringify`'s, so no spaces) hold an error at all: a `"message":` key and a
 * `"code":` key whose value is of the code grammar? A key inside a string is escaped (`\"code\":`)
 * and so does not match; a false hit only costs the walk.
 */
const mayHoldError = (text: string): boolean => text.includes('"message":') && /"code":"[A-Z][A-Z0-9_]*"/.test(text);

/**
 * `value` as the text the wire carries (#323 Task 3b), JSON like `JSON.stringify`'s, with every
 * error in it (an object with a `code` of the code grammar and a string `message`: a request's or
 * a stream's failure, a job row's `error` and `itemErrors`, a node's or an event's error) stamped
 * with `class`, its code's catalogue row's. An entry of a list named `warnings` is not stamped,
 * nor is a code the catalogue does not list (arch §19: it gets no class, so one it arrives with
 * is dropped; a reader takes it as `internal`). Nothing is changed in `value`: the stamp exists
 * only in the text.
 */
export function wireJson(value: unknown): string {
  const text = JSON.stringify(value);
  if (text === undefined || !mayHoldError(text)) return text;
  const warnings = new WeakSet<object>();
  return JSON.stringify(value, function (this: unknown, key: string, v: unknown): unknown {
    if (typeof v !== "object" || v === null) return v;
    if (Array.isArray(v)) {
      if (key === "warnings") warnings.add(v);
      return v;
    }
    const o = v as Record<string, unknown>;
    if (!isError(o) || (Array.isArray(this) && warnings.has(this))) return v;
    const code = o.code as string;
    if (Object.hasOwn(ERROR_CLASS, code)) return { ...o, class: ERROR_CLASS[code as keyof typeof ERROR_CLASS] };
    if (!Object.hasOwn(o, "class")) return v;
    const { class: _dropped, ...rest } = o;
    return rest;
  });
}

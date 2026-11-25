// Writers are strict, in tests (arch D51, #323 Task 3): the errors a frame carries, wherever they
// sit (a request's failure, a stream's, a job row's `FinErrorData`, a node's or event's error, a
// warning), checked against the error catalogue. `protocol.ts` `strictFrame` runs it on every
// frame it encodes when `FIN_STRICT_ERRORS=1`, and `strictAnswer` on every body the HTTP front
// (`http/front.ts`) and the media route (`media/http.ts`) send (#705); production never does (an
// error is sent as raised).
import { checkDetails } from "@finisher/contracts";

/** An error whose details its code's catalogue row refuses: where it sits in the frame, and why. */
export interface Refusal {
  readonly code: string;
  readonly path: string;
  readonly reason: string;
}

const CODE = /^[A-Z][A-Z0-9_]*$/;

/**
 * Every error in `value` whose details its code's row refuses (`checkDetails`). An error is an
 * object with a `code` of the code grammar and a string `message`; missing details are `{}`. A
 * code the catalogue does not list is not checked.
 */
export function refusedErrors(value: unknown, path = "$", out: Refusal[] = []): Refusal[] {
  if (Array.isArray(value)) {
    value.forEach((v, i) => refusedErrors(v, `${path}[${i}]`, out));
    return out;
  }
  if (typeof value !== "object" || value === null) return out;
  const o = value as Record<string, unknown>;
  if (typeof o.code === "string" && typeof o.message === "string" && CODE.test(o.code)) {
    const reason = checkDetails(o.code, Object.hasOwn(o, "details") ? o.details : {});
    if (reason !== undefined) out.push({ code: o.code, path: `${path}.details`, reason });
  }
  for (const [k, v] of Object.entries(o)) refusedErrors(v, `${path}.${k}`, out);
  return out;
}

/** The log line and the `INTERNAL` message of strict mode's refusals (the RPC and HTTP paths alike). */
export function refusalTexts(refused: ReadonlyArray<Refusal>): { readonly log: string; readonly message: string } {
  const text = refused.map((r) => `${r.code} at ${r.path}: ${r.reason}`).join("; ");
  return { log: `finisherd: FIN_STRICT_ERRORS: ${text}\n`, message: `an error's details are not what its catalogue row declares (FIN_STRICT_ERRORS): ${text}` };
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

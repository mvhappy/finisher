// Writers are strict, in tests (arch D51, #323 Task 3): the errors a frame carries, wherever they
// sit (a request's failure, a stream's, a job row's `FinErrorData`, a node's or event's error, a
// warning), checked against the error catalogue. `protocol.ts` `strictFrame` runs it on every
// frame it encodes when `FIN_STRICT_ERRORS=1`; production never does (an error is sent as raised).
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

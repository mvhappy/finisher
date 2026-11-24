// The protocol range this server speaks (arch D39, spec §3.6): the hello, the WebSocket upgrade,
// its 426 answers and the environment descriptor all read this one value. It imports nothing but
// the contracts, so a client's tests can run the server's version check without loading the
// engine (`packages/preview/test/support/ws-server.ts`).
import { PROTOCOL_MIN, PROTOCOL_VERSION, type ProtocolRange, WS_PROTOCOL_PREFIX } from "@finisher/contracts";

export const SERVER_PROTOCOL: ProtocolRange = { min: PROTOCOL_MIN, max: PROTOCOL_VERSION };

/** A version's subprotocol, `finisher.v<n>`. */
export type WsProtocol = `${typeof WS_PROTOCOL_PREFIX}${number}`;
const VERSION_RE = /^finisher\.v([1-9]\d*)$/;

/** The highest offered `finisher.v<n>` inside `range` (strictly spelled), or `undefined`. */
export function chooseProtocol(offers: Iterable<string>, range: ProtocolRange = SERVER_PROTOCOL): WsProtocol | undefined {
  let best: number | undefined;
  for (const p of offers) {
    const n = Number(VERSION_RE.exec(p)?.[1]);
    if (Number.isSafeInteger(n) && n >= range.min && n <= range.max && (best === undefined || n > best)) best = n;
  }
  return best === undefined ? undefined : `${WS_PROTOCOL_PREFIX}${best}`;
}

/** The upgrade's answer to offers that name no version of `range` (`chooseProtocol` found none). */
export function versionRefusal(range: ProtocolRange = SERVER_PROTOCOL): { status: 426; reason: "badVersion"; body: { protocol: ProtocolRange } } {
  return { status: 426, reason: "badVersion", body: { protocol: range } };
}

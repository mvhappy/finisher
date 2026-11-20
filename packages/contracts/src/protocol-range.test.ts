import { Schema } from "effect";
import { expect, test } from "vitest";
import { HELLO_DEFAULT_PROTOCOL, negotiateProtocol, PROTOCOL_MIN, PROTOCOL_VERSION, ServerHelloPayload } from "./index.ts";

const r = (min: number, max: number) => ({ min, max });

test("negotiate_protocol: the highest version both ranges hold", () => {
  expect(negotiateProtocol(r(2, 3), r(2, 2))).toBe(2);
  expect(negotiateProtocol(r(2, 3), r(2, 5))).toBe(3);
  expect(negotiateProtocol(r(3, 4), r(1, 3))).toBe(3);
});

test("negotiate_protocol: an absent range is the constant {2, 2}, not the current version", () => {
  expect(HELLO_DEFAULT_PROTOCOL).toEqual(r(2, 2));
  expect(negotiateProtocol(r(2, 3), undefined)).toBe(2);
  expect(negotiateProtocol(r(3, 4), undefined)).toBeUndefined();
});

test("negotiate_protocol: disjoint or inverted ranges do not meet", () => {
  expect(negotiateProtocol(r(2, 2), r(3, 4))).toBeUndefined();
  expect(negotiateProtocol(r(3, 4), r(1, 2))).toBeUndefined();
  expect(negotiateProtocol(r(2, 3), r(3, 2))).toBeUndefined();
});

test("protocol_min: the server's range is not empty", () => {
  expect(PROTOCOL_MIN).toBeGreaterThanOrEqual(1);
  expect(PROTOCOL_MIN).toBeLessThanOrEqual(PROTOCOL_VERSION);
});

test("hello_payload: takes an optional range of integers from 1", () => {
  const decode = Schema.decodeUnknownSync(ServerHelloPayload);
  expect(decode({}).protocol).toBeUndefined();
  expect(decode({ protocol: r(2, 3) }).protocol).toEqual(r(2, 3));
  expect(() => decode({ protocol: r(0, 2) })).toThrow();
  expect(() => decode({ protocol: { min: 2.5, max: 3 } })).toThrow();
  expect(() => decode({ protocol: { min: 2 } })).toThrow();
});

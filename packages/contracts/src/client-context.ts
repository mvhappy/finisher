// `ClientContext` (arch D50, control-plane §9; #319): what the person's editor shows when they send
// a prompt, so "caption the selected clips" can resolve. Ids only, never names or paths (as the
// plugin bridge's `context.get`); times are the model's rationals, in timeline time. The project
// and branch are the session's. Owner decision (2026-11-20): optional `branch` and `rev` (where
// the ids were read) come with arch D41's seen-rev reads, not before.
import { Schema } from "effect";
import { RationalSchema } from "./generated/schemas.ts";

/** The most entries a selection carries, and the longest id. */
export const CLIENT_SELECTION_MAX = 256;
export const CLIENT_ID_MAX = 128;

/** An entity id: 1–128 characters, no control, whitespace or angle-bracket characters. */
export const ClientId = Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(CLIENT_ID_MAX), Schema.isPattern(/^[^\s<>\p{Cc}\p{Cf}]+$/u));

export const ClientSelected = Schema.Struct({
  kind: Schema.Literals(["item", "track", "asset", "marker", "transition"]),
  id: ClientId,
});

/** A time: the model's rational, at most 64 characters (#319 review: the block stays small). */
export const ClientTime = RationalSchema.check(Schema.isMaxLength(64));

/** Unknown fields are tolerated and dropped (arch D39). */
export const ClientContext = Schema.Struct({
  timeline: Schema.optionalKey(ClientId),
  selection: Schema.optionalKey(Schema.Array(ClientSelected).check(Schema.isMaxLength(CLIENT_SELECTION_MAX))),
  playhead: Schema.optionalKey(ClientTime),
  visible: Schema.optionalKey(Schema.Struct({ from: ClientTime, to: ClientTime })),
});
export type ClientContext = typeof ClientContext.Type;

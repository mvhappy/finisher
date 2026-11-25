// The agent records as the wire carries them (#571: renamed at the edge, `Schema.encodeKeys`):
// the console reads the server's answers as sent, never decoded, so it types them by the
// contracts' encoded side and a renamed key fails to compile here instead of reading `undefined`.
import type { Approval, ListedHook, ListedRule, ListedSavedPrompt, Node, Run, Session, WATCH_ITEM_TYPES, WatchItem } from "@finisher/contracts";

export type WireApproval = (typeof Approval)["Encoded"];
export type WireNode = (typeof Node)["Encoded"];
export type WireRun = (typeof Run)["Encoded"];
export type WireSession = (typeof Session)["Encoded"];
/** A known watch item (an unknown `type` is D39's open member, which the console skips). */
export type WireWatchItem = Extract<(typeof WatchItem)["Encoded"], { readonly type: (typeof WATCH_ITEM_TYPES)[number] }>;
export type WireListedRule = (typeof ListedRule)["Encoded"];
export type WireListedHook = (typeof ListedHook)["Encoded"];
export type WireSavedPrompt = (typeof ListedSavedPrompt)["Encoded"];

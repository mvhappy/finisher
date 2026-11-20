// The review workflow's request payloads, as `ReviewWorkflow` takes them (re-exported there).
import type { Snapshot } from "@finisher/contracts";
import type { DecisionInput } from "./store.ts";

export interface ReviewRequest {
  readonly projectId: string;
  readonly source: string;
  readonly into?: string | undefined;
  readonly title: string;
  readonly summary?: string | undefined;
}

export interface ReviewDecide {
  readonly itemId: string;
  readonly expect: Snapshot;
  readonly decisions?: ReadonlyArray<DecisionInput> | undefined;
  readonly requestChanges?: { readonly reason?: string | undefined } | undefined;
}

export interface ReviewClose {
  readonly itemId: string;
  readonly state: "rejected" | "dismissed";
}

export interface ReviewCommentReq {
  readonly itemId: string;
  readonly body: string;
  readonly at?: string | undefined;
  readonly txId?: string | undefined;
}

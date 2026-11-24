// The history feature (#230): branches, history and the read cursors (plan 4B Task 18, arch D41),
// their rules and their streams (none). Payloads are in `history.ts` and `branch-seen.ts`.
import { Rpc } from "effect/rpc";
import { BranchSeenAckPayload, BranchSeenAckSuccess, BranchSeenPayload, BranchSeenSuccess } from "../branch-seen.ts";
import { FinError } from "../errors.ts";
import { BranchCreatePayload, BranchCreateSuccess, BranchListPayload, BranchListSuccess, BranchSetPayload, HistoryCheckpointPayload, HistoryCherryPickPayload, HistoryLogPayload, HistoryLogSuccess, HistoryMergePayload, HistoryRedoPayload, HistoryResultSuccess, HistoryRevertPayload, HistoryUndoPayload, MergeReportSuccess, RecordSuccess } from "../history.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  /** Plan 4B Task 18: branches and history. Every committed record reaches its branch's subscribers. */
  Rpc.make("branch.create", { payload: BranchCreatePayload, success: BranchCreateSuccess, error: FinError }),
  Rpc.make("branch.list", { payload: BranchListPayload, success: BranchListSuccess, error: FinError }),
  Rpc.make("branch.set", { payload: BranchSetPayload, success: RecordSuccess, error: FinError }),
  Rpc.make("history.undo", { payload: HistoryUndoPayload, success: HistoryResultSuccess, error: FinError }),
  Rpc.make("history.redo", { payload: HistoryRedoPayload, success: HistoryResultSuccess, error: FinError }),
  Rpc.make("history.checkpoint", { payload: HistoryCheckpointPayload, success: RecordSuccess, error: FinError }),
  Rpc.make("history.merge", { payload: HistoryMergePayload, success: MergeReportSuccess, error: FinError }),
  Rpc.make("history.cherryPick", { payload: HistoryCherryPickPayload, success: HistoryResultSuccess, error: FinError }),
  Rpc.make("history.revert", { payload: HistoryRevertPayload, success: HistoryResultSuccess, error: FinError }),
  Rpc.make("history.log", { payload: HistoryLogPayload, success: HistoryLogSuccess, error: FinError }),
  // Arch D41 (#303): the read cursors.
  Rpc.make("branch.seen", { payload: BranchSeenPayload, success: BranchSeenSuccess, error: FinError }),
  Rpc.make("branch.seen.ack", { payload: BranchSeenAckPayload, success: BranchSeenAckSuccess, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];
const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];

export const RULES: RulesFor<typeof RPCS> = {
  // A new branch is the writer's own; its parent is only read.
  "branch.create": { scopes: ["project.write"], resolve: BRANCH, writes: [], author: "author" },
  "branch.list": { scopes: ["project.read"], resolve: PROJECT },
  "branch.set": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.undo": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.redo": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.checkpoint": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.merge": { scopes: ["project.write"], resolve: BRANCH, writes: ["into"] },
  "history.cherryPick": { scopes: ["project.write"], resolve: BRANCH, writes: ["into"] },
  "history.revert": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.log": { scopes: ["project.read"], resolve: BRANCH },
  // Arch D41 (#303): the read cursors.
  "branch.seen": { scopes: ["project.read"], resolve: BRANCH },
  "branch.seen.ack": { scopes: ["project.read"], resolve: BRANCH },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];

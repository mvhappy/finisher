// `agent.context` (plan 7G Task 6, Decision 15; spec 7 §11.2): one server view of where the
// caller is, which `fin context` prints in ≤ 800 tokens and `fin budget` prints the budget part
// of. `project.read`, any principal.
//
// - **A session sees its own:** its default branch and tries (`session_state`), its own open
//   cards (open and not past `expiresAt`, as the approvals' own rule, `approvals.ts`), its own
//   children and its own notes, never its parent's or a sibling's (each read is by the caller's
//   session id). Its project only: another one is `PROJECT_NOT_FOUND`, as reach answers for a
//   project it cannot see.
// - **A person** (or an agent credential that is no session's) gets the project and `main`:
//   a person's default branch and tries are `fin`'s own `fin-config.json`, so `fin` puts them in.
// - **Budget:** the ledger's tokens, money and wall clock (`limit`, `used`, `reserved`, `left`)
//   and the current run's model and tool calls against their caps. No render minutes (OD10).
// - Notes are the `note` nodes of 7G Task 7 (`notes.ts`): their count and the newest 5, each text
//   cut to 200 characters (code points; a note over the node's inline size is read from its blob).
import { type AgentContextPayload, type AgentContextSuccess, CONTEXT_BUDGET_KINDS, CONTEXT_NEWEST, CONTEXT_NOTE_CHARS, type ContextBudget, type ContextBudgetKind, type ContextBudgetLine, type FinError, isAgentSession, type Principal, type Session } from "@finisher/contracts";
import type { BranchView } from "@finisher/core-types";
import { Effect } from "effect";
import { attempt, finError } from "../errors.ts";
import type { TrustedRoot } from "../project-root.ts";
import type { Reading } from "./budget.ts";
import { heldBudgetCard } from "./budget-card.ts";
import type { BudgetKind } from "./ledger.ts";
import type { AgentStore } from "./store.ts";

/** What the view reads of the projects. */
export interface ContextProjects {
  readonly branches: (projectId: string) => Effect.Effect<ReadonlyArray<BranchView>, FinError>;
  readonly snapshot: (projectId: string, branch: string) => Effect.Effect<{ readonly rev: number; readonly project: unknown }, FinError>;
  /** The project's folder (`fin note` writes the session's workspace in it). */
  readonly dirOf: (projectId: string) => string | undefined;
  /** The project's folder as the registry last opened it (`fin note`'s root, #396): a project never opened here is opened, and a failed open rejects with its error (#620). */
  readonly rootOf: (projectId: string) => Promise<TrustedRoot | undefined>;
}

export interface ContextDeps {
  readonly store: AgentStore;
  readonly projects: ContextProjects;
  /** The session's budget readings (`RuntimeEngine.budgetOf(s).readings()`). */
  readonly budget: (s: Session) => ReadonlyArray<Reading>;
  /** The agent clock: a card past its `expiresAt` is lapsed, not open (unless a held budget card). */
  readonly now: () => number;
}

const notFound = (projectId: string) => finError("PROJECT_NOT_FOUND", "no such project", { projectId }, "ask about your own project: run fin context without --project");

/** The ledger kind each answered kind reads; the call caps are the run's, held nowhere else. */
const LEDGER: Partial<Record<ContextBudgetKind, BudgetKind>> = { tokens: "tokens", moneyMicros: "money", wallMs: "wallMs" };
const READING: Record<ContextBudgetKind, Reading["kind"]> = { tokens: "tokens", moneyMicros: "money", wallMs: "wallMs", modelCalls: "modelCalls", toolCalls: "toolCalls" };

function budgetOf(deps: ContextDeps, s: Session): ContextBudget {
  const readings = new Map(deps.budget(s).map((r) => [r.kind, r]));
  const line = (k: ContextBudgetKind): ContextBudgetLine => {
    const r = readings.get(READING[k]) ?? { used: 0, limit: 0 };
    const ledger = LEDGER[k];
    const reserved = ledger === undefined ? 0 : deps.store.ledger().read(s.id, ledger).reserved;
    return { kind: k, limit: r.limit, used: r.used, reserved, left: Math.max(0, r.limit - r.used - reserved) };
  };
  return CONTEXT_BUDGET_KINDS.map(line);
}

const nameOf = (project: unknown) => {
  const name = (project as { name?: unknown } | null)?.name;
  return typeof name === "string" ? name : "";
};

/** The project and the branch `branchId` (its reference and head); the views for naming tries. */
function where(deps: ContextDeps, projectId: string, branchId: string) {
  return Effect.gen(function* () {
    const branches = yield* deps.projects.branches(projectId);
    const snap = yield* deps.projects.snapshot(projectId, branchId);
    const view = branches.find((b) => b.id === branchId || (branchId === "main" && b.name === "main"));
    return {
      branches,
      project: { id: projectId, name: nameOf(snap.project) },
      branch: view?.display ?? branchId,
      head: view?.head ?? snap.rev,
    };
  });
}

/** The session's notes: how many, the newest with their text cut to `CONTEXT_NOTE_CHARS` characters. */
function notesOf(deps: ContextDeps, s: Session) {
  return attempt(async () => {
    const newest = await Promise.all(
      deps.store.notes.newest(s.id, CONTEXT_NEWEST).map(async (n) => {
        const text = ((await deps.store.payload(n)) as { text?: unknown } | null)?.text;
        return { node: n.id, createdAt: n.createdAt, text: typeof text === "string" ? Array.from(text).slice(0, CONTEXT_NOTE_CHARS).join("") : "" };
      }),
    );
    return { notes: newest, notesTotal: deps.store.notes.count(s.id) };
  });
}

function sessionView(deps: ContextDeps, s: Session): Effect.Effect<AgentContextSuccess, FinError> {
  return Effect.gen(function* () {
    const state = deps.store.state(s.id);
    const now = deps.now();
    const w = yield* where(deps, s.projectId, state.defaultBranch);
    const display = (id: string) => w.branches.find((b) => b.id === id)?.display ?? id;
    // Every list is the caller's own, newest first.
    const open = deps.store
      .approvals(s.id)
      .filter((a) => a.status === "open" && (a.expiresAt > now || heldBudgetCard(a, s)))
      .sort((a, b) => b.requestedAt - a.requestedAt || (a.id < b.id ? 1 : -1));
    const commandOf = (subject: unknown) => {
      const c = (subject as { command?: unknown } | null)?.command;
      return typeof c === "string" ? { command: c } : {};
    };
    const children = deps.store.tree.children(s.id);
    const newestChildren = children.length === 0 ? [] : deps.store.list({ parent: s.id, limit: CONTEXT_NEWEST }).sessions;
    const tries = [...state.tries].reverse().map((t) => display(t.branch));
    return {
      project: w.project,
      branch: w.branch,
      head: w.head,
      session: s.id,
      mode: s.mode,
      role: s.role,
      harness: s.harness,
      model: s.model,
      ...(s.parent === undefined ? {} : { parent: s.parent }),
      budget: budgetOf(deps, s),
      approvals: open.slice(0, CONTEXT_NEWEST).map((a) => ({ id: a.id, kind: a.kind, ...commandOf(a.subject) })),
      approvalsTotal: open.length,
      children: newestChildren.map((c) => ({ session: c.id, role: c.role, status: c.status })),
      childrenTotal: children.length,
      ...(yield* notesOf(deps, s)),
      tries,
      triesTotal: tries.length,
    };
  });
}

/** `agent.context` for `p`. */
export function agentContext(deps: ContextDeps, p: Principal, req: AgentContextPayload): Effect.Effect<AgentContextSuccess, FinError> {
  return Effect.suspend((): Effect.Effect<AgentContextSuccess, FinError> => {
    const s = isAgentSession(p) ? deps.store.get(p.id) : undefined;
    if (s !== undefined && s.projectId !== req.projectId) return Effect.fail(notFound(req.projectId));
    if (req.only === "budget") return Effect.succeed(s === undefined ? {} : { budget: budgetOf(deps, s) });
    if (s !== undefined) return sessionView(deps, s);
    return Effect.map(where(deps, req.projectId, "main"), (w) => ({ project: w.project, branch: w.branch, head: w.head, tries: [], triesTotal: 0 }));
  });
}

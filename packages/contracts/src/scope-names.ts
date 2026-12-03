// The closed scope vocabulary (spec §4.5, plan 5A Decision 18) and the human-only scopes (spec
// §4.6), a leaf module (#230): `auth.ts` reads them, and the contract's feature modules reach
// `auth.ts` through their schemas while `scopes.ts` loads them, so they cannot live there.
import { Schema } from "effect";

export const SCOPES = [
  "public",
  "server.read",
  "project.read",
  "project.create",
  "project.write",
  "project.admin",
  "project.ingest",
  "project.confirm",
  "fonts.fetch",
  "branch.protected",
  "review.write",
  "review.decide",
  "jobs.read",
  "jobs.submit",
  "jobs.control",
  "library.read",
  "library.scan",
  "library.admin",
  "diagnostics.read",
  "diagnostics.record",
  "diagnostics.admin",
  "settings.admin",
  "auth.admin",
  "plugin.read",
  "plugin.install",
  "plugin.admin",
  "plugin.suggest",
  "agent.read",
  "agent.run",
  "agent.approve",
  "agent.admin",
] as const;

export const ScopeSchema = Schema.Literals(SCOPES);
export type Scope = typeof ScopeSchema.Type;

/** Scopes only a person holds (spec §4.6): never `local`, `agent` or `mcp`. */
export const HUMAN_ONLY: ReadonlySet<Scope> = new Set<Scope>([
  "project.confirm",
  // Remote ingest (Decision 5): a paired device's own uploads into a project's `sources/`; no agent,
  // MCP or `local` credential ever holds it.
  "project.ingest",
  "library.admin",
  "diagnostics.admin",
  "settings.admin",
  "auth.admin",
  "plugin.install",
  "plugin.admin",
  // Sub-project 7 (§3.5): answering approvals is a person's; deleting sessions and the provider
  // settings are the owner's. `agent.run` and `agent.read` are not human-only: `fin` drives
  // sessions as `local`, and 7B lets a parent agent drive its own children.
  "agent.approve",
  "agent.admin",
]);

/**
 * Scopes no agent session's mode may hold, beside every human-only one (spec §6.1): a role may
 * not `allow` one either. `fin-plugin-api` mirrors this set (`scripts/registries/role-scopes.mjs`),
 * so install validation refuses a pack's role for what the server refuses (8J Task 7).
 */
export const NEVER_SESSION_SCOPES: ReadonlySet<Scope> = new Set<Scope>([
  ...HUMAN_ONLY,
  "project.create",
  "project.admin",
  "branch.protected",
  "review.decide",
  "jobs.control",
  "fonts.fetch",
]);

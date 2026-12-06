// Stage 4 of the chain (spec §4.4, §4.5, §4.6; plan 5A Decisions 18–21): every scope the RPC
// needs (all of them), the human-only rule, and reach (the principal's projects and, for
// principals with roots, every resolved path). In this order:
//   0a. who a rule admits (`only`, a named rule predicate of `RULE_WHO`, arch D53: a session's
//      own state, 7A's session driving): `SCOPE_DENIED` for anyone else, whatever scopes it holds;
//   0. device-only payloads (training on, Decision 21): `CONSENT_UI_ONLY` for every other
//      principal, the console too, before the human check;
//   0b. the personal waiver (sub-project 9 plan decision P6, `waivedScopes`): for a payload its
//      rule calls `personal`, sent by a person's own device, the rule's own scopes are not asked
//      in steps 1 and 2. Nothing else changes: any other caller, and any other payload, is
//      checked as before;
//   1. human-only, over every scope the call needs: its refusal tells a person what to do,
//      which `SCOPE_DENIED` does not. A person's principal is refused too when its connection's
//      peer process descends from a live agent session's CLI process, or cannot be cleared
//      (Task AM-Q6, AM-16). Which human-only scopes a call needs follows from its payload alone,
//      never from whether a project is open (`scopes.test.ts` pins it);
//   2. the RPC's own scopes;
//   3. reach;
//   4. the scopes the resolved facts add (attaching or loading, a reopen), so that a refusal
//      never tells a caller whether a project outside its reach is open here (review of
//      Task 5, L1);
//   5. a call that acts beyond any one project (`allProjects`) needs `projects: "*"`
//      (5C-2 review M2: `SCOPE_DENIED {reason: reach}`).
// Reach to a path outside a principal's roots is granted by one catalogued library row (5D).
// A device's roots are the server's allowed roots (5B Decision 32, `rootsOf`).
import { isAbsolute, normalize } from "node:path";
import {
  baseScopes,
  escalatedScopes,
  type FinError,
  type FinRpcTag,
  HUMAN_ONLY,
  isAgentSession,
  isDevice,
  type Principal,
  requiredScopes,
  RULE_WHO,
  ruleOf,
  type Scope,
} from "@finisher/contracts";
import { Effect } from "effect";
import type { AgentOrigin } from "../connections.ts";
import { personPresent, personsOwnDevice } from "../principal.ts";
import type { ChainHooks } from "./hooks.ts";
import { agentProcess as agentProcessRefusal, consentUiOnly, humanOnly, outOfReach, pathNotAllowed, reachDenied, scopeDenied, wrongKind } from "./fixes.ts";
import { canonicalKnown, unspellable } from "./canonical.ts";
import { type ChainProjects, inside, libraryReach, type Resolved, rootsOf } from "./resolve.ts";

/**
 * Where the caller's peer process comes from (plan 7D/7E auto modes, Task AM-Q6;
 * `Connections.agentOriginOf`): a session's CLI's, or not cleared. Asked only when a human
 * principal needs a person.
 */
export type AgentProcess = () => AgentOrigin | undefined;

/**
 * The human-only rule: a principal that is not a person is refused; so is a person's principal
 * whose connection's peer process an agent session started (AM-16), whatever key it proved.
 */
function humanRefusal(tag: string, scope: Scope, principal: Principal, agentProcess: AgentProcess | undefined): FinError | undefined {
  // person-check: not a person's principal at all; presence is asked next
  if (!principal.human) return humanOnly(tag, scope, principal);
  const origin = agentProcess?.();
  return personPresent(principal, () => origin) ? undefined : agentProcessRefusal(tag, scope, principal, origin!);
}

/**
 * The scopes a call is not asked for (sub-project 9 plan decision P6): the rule's own, when the
 * rule says the payload is `personal` (a personal customise key at the `user` layer, by the kernel
 * key table) and the caller is a person's own device with the person present. For every other
 * call, none. The only place a scope is waived.
 */
function waivedScopes(tag: FinRpcTag, payload: unknown, principal: Principal, agentProcess: AgentProcess | undefined): ReadonlyArray<Scope> {
  return ruleOf(tag).personal?.(payload as never) === true && personsOwnDevice(principal, agentProcess) ? baseScopes(tag) : [];
}

/** One walk per request, however many checks ask (AM-Q6); the chain shares it with the handler. */
export function once(f: AgentProcess | undefined): AgentProcess | undefined {
  if (f === undefined) return undefined;
  let asked = false;
  let origin: AgentOrigin | undefined;
  return () => {
    if (!asked) [asked, origin] = [true, f()];
    return origin;
  };
}

/** The scope half of stage 4: human-only first, then every required scope. */
export function checkScopes(tag: string, required: ReadonlyArray<Scope>, principal: Principal, agentProcess?: AgentProcess): FinError | undefined {
  const human = required.find((s) => HUMAN_ONLY.has(s));
  const refusal = human === undefined ? undefined : humanRefusal(tag, human, principal, agentProcess);
  if (refusal !== undefined) return refusal;
  const missing = required.filter((s) => !principal.scopes.includes(s));
  return missing.length > 0 ? scopeDenied(tag, missing, principal) : undefined;
}

export function authorize(
  tag: FinRpcTag,
  principal: Principal,
  payload: unknown,
  resolved: Resolved,
  deps: ChainProjects,
  hooks: ChainHooks = {},
  peerAgent?: AgentProcess,
): Effect.Effect<void, FinError> {
  const agentProcess = once(peerAgent);
  return Effect.gen(function* () {
    const only = ruleOf(tag).only;
    if (only !== undefined && !RULE_WHO[only].test(principal)) return yield* Effect.fail(wrongKind(tag, principal, only));
    if (!isDevice(principal) && ruleOf(tag).deviceOnly?.(payload as never) === true) {
      return yield* Effect.fail(consentUiOnly(tag, principal));
    }
    const waived = waivedScopes(tag, payload, principal, agentProcess);
    const asked = (scopes: ReadonlyArray<Scope>) => scopes.filter((s) => !waived.includes(s));
    const human = asked(requiredScopes(tag, payload, resolved.facts)).find((s) => HUMAN_ONLY.has(s));
    const refusal = human === undefined ? undefined : humanRefusal(tag, human, principal, agentProcess);
    if (refusal !== undefined) return yield* Effect.fail(refusal);
    const refused = checkScopes(tag, asked(baseScopes(tag)), principal, agentProcess);
    if (refused !== undefined) return yield* Effect.fail(refused);
    if (principal.projects !== "*") {
      const allowed = principal.projects;
      // `project.open` by folder: a folder that names no project, and one that names a project
      // outside the principal's reach, get the same answer, without the id, so a caller cannot
      // learn which folders are projects or what they are (review of Task 6, finding 5). A
      // folder that names no project cannot be checked: closed, as an unknown project.
      if (tag === "project.open" && (resolved.openedProject === undefined || !allowed.includes(resolved.openedProject))) {
        return yield* Effect.fail(outOfReach(undefined));
      }
      const outside = resolved.projects.find((p) => !allowed.includes(p));
      if (outside !== undefined) return yield* Effect.fail(outOfReach(outside));
    }
    // The session's own refusals (a mode that forbids the call), then the payload's scopes, before
    // its paths: a call the principal may not make at all (a real `tx.commit` by a reader) is
    // `SCOPE_DENIED`, whatever it names.
    if (hooks.authorize !== undefined) yield* hooks.authorize(tag, principal, resolved);
    const escalated = checkScopes(tag, escalatedScopes(tag, payload, resolved.facts), principal, agentProcess);
    if (escalated !== undefined) return yield* Effect.fail(escalated);
    const invalid = hooks.validate?.(tag, resolved.payload);
    if (invalid !== undefined) return yield* Effect.fail(invalid);
    // A device's `project.open` folder (5B Decision 32), and the recorded folder of a project
    // its call reopens by id (a reopened folder would join its roots; review of Task 11), or reads
    // from its index without a reopen (`indexedDir`, `projectReach`: 8I Task 10 re-review).
    // Other principals' folders are reach by their project's id.
    // A folder named by id is refused as recorded, never as where a link in its place leads (#318).
    // A path is refused as sent, never as where a link on the way leads (#503).
    const checks: Array<{ readonly path: string; readonly shown: string }> = resolved.paths.map((p) => ({ path: p, shown: resolved.shown?.get(p) ?? p }));
    if (isDevice(principal)) {
      if (resolved.openDir !== undefined) checks.push({ path: resolved.openDir, shown: resolved.openDirShown ?? resolved.openDir });
      if (resolved.facts.reopens === true || resolved.facts.indexedDir === true) {
        for (const id of resolved.projects) {
          // An `indexedDir` call checks the folder its handler will use (`projectDirs`, captured at
          // resolution); one with none captured uses no folder, so there is nothing to check.
          if (resolved.facts.indexedDir === true) {
            // Already canonical (resolution resolved it once): checked exactly as the handler will use it.
            const captured = resolved.facts.projectDirs?.[id];
            if (captured !== undefined) checks.push({ path: captured, shown: captured });
            continue;
          }
          const dir = deps.isOpen(id) ? undefined : deps.indexedDirOf?.(id);
          // Read as bytes (#543): one with no UTF-8 spelling is checked as inside no root, so refused.
          if (dir !== undefined) checks.push({ path: (yield* canonicalKnown(dir)) ?? unspellable(dir), shown: dir });
        }
      }
    }
    // Roots are worked out only for a call that names a path.
    const folders = checks.length === 0 ? undefined : yield* rootsOf(principal, deps, resolved.pathsIn);
    if (folders !== undefined) {
      // Sub-project 7A: an agent session also reaches the libraries its project references.
      const roots = [...folders, ...(hooks.extraRoots === undefined ? [] : yield* hooks.extraRoots(principal, resolved.pathsIn))];
      for (const { path: p, shown } of checks) {
        if (roots.some((r) => inside(p, r))) continue;
        // 5D Decision 47: a library file is reached by its catalogued row, in a library the
        // principal reaches (never by a prefix, never through an alias).
        if (resolved.probePaths.includes(p) && principal.scopes.includes("library.read") && deps.libraryFile !== undefined) {
          const row = yield* deps.libraryFile(p);
          if (row !== undefined && libraryReach(principal, row.library)) continue;
        }
        return yield* Effect.fail(pathNotAllowed(tag, shown, { linked: linkedOut(shown, p, roots), agent: isAgentSession(principal) }));
      }
    }
    if (principal.projects !== "*" && ruleOf(tag).allProjects?.(payload as never) === true) return yield* Effect.fail(reachDenied(tag, principal));
    // Resolve's refusals that name what only a caller in reach may see (#503: a link's target).
    if (resolved.afterReach !== undefined) return yield* Effect.fail(resolved.afterReach);
  });
}

/**
 * Whether `shown`, the path as sent, is inside one of `roots` by name while `p`, where it leads,
 * is not (#620): a link on the way leads outside. A path with a `..` segment, or a Windows
 * drive-relative one (`C:foo`), is never inside by name; another relative path is the project's.
 */
function linkedOut(shown: string, p: string, roots: ReadonlyArray<string>): boolean {
  if (shown === p || shown.split(/[\\/]/).includes("..")) return false;
  if (isAbsolute(shown)) return roots.some((r) => inside(normalize(shown), r));
  return !/^[A-Za-z]:/.test(shown);
}

/**
 * The ticket mint (`auth.ticket`, called from `handlers.ts`): a human principal in an agent's
 * process gets no ticket, so it cannot carry a person's principal onto the loopback WebSocket,
 * which has no peer process to check (AM-16: refused at the mint rather than the ticket tainted).
 * Every other principal's tickets carry its own principal and are unaffected.
 */
export function ticketRefused(principal: Principal, agentProcess?: AgentProcess): FinError | undefined {
  // person-check: not a person's principal: its own tickets; presence is asked next
  if (!principal.human) return undefined;
  const origin = agentProcess?.();
  return personPresent(principal, () => origin) ? undefined : agentProcessRefusal("auth.ticket", undefined, principal, origin!);
}

// The `auth.*` and `console.challenge` handlers (contracts' `rpc/auth.ts`) as a handler module over
// the server's one context (#230): the handshake's proof, tickets, `whoami`, revoking oneself, the
// console's confirmations, the owner's audit log and the owner's credentials.
import { randomBytes } from "node:crypto";
import { isDevice } from "@finisher/contracts";
import { Effect } from "effect";
import { revokeSelf } from "./handshake.ts";
import { KEY_BYTES } from "./crypto.ts";
import { revokeCredential, rotateMaster } from "./revoke.ts";
import { issueChallenge, mayChallenge, noteMinted } from "./challenges.ts";
import { ticketRefused } from "../chain/authorize.ts";
import { whoamiAuthor } from "../chain/policy.ts";
import { finError, toFinError } from "../errors.ts";
import { auditList, auditPurge } from "../server-admin.ts";
import { type HandlerCtx, handlersOf } from "../handler-ctx.ts";

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { connections, handshake, audit, tickets, everyConnection, credentials, deviceAccess, admin, principalOf, guard, ownerRevoke, hooks, defaultBranchOf } = ctx;
  return handlersOf({
    "auth.prove": (req, { client }) => guard("auth.prove", handshake.prove(connections, client.id, req)),
    // One-time WebSocket tickets (5A Decision 23), bound to the caller's principal.
    "auth.ticket": ({ ttlS }, options) =>
      guard(
        "auth.ticket",
        Effect.try({ try: () => {
          const principal = principalOf(options);
          // No person's ticket for an agent's own process (AM-Q6, `ticketRefused`).
          const refused = ticketRefused(principal, () => connections.agentOriginOf(options.client.id));
          if (refused !== undefined) {
            const details = { rpc: "auth.ticket", transport: connections.transport, rule: "humanOnly", reason: "agentProcess" };
            audit.append({ kind: "auth.denied", principal: { kind: principal.kind, id: principal.id }, outcome: "denied", code: refused.code, details });
            throw refused;
          }
          // `TICKET_LIMIT` past the principal's mint rate or the global cap.
          const minted = tickets.mint(principal, ttlS, `${connections.transport}:${options.client.id}`);
          audit.append({
            kind: "auth.ticket",
            principal: { kind: principal.kind, id: principal.id },
            outcome: "ok",
            details: { transport: connections.transport },
          });
          return minted;
        }, catch: toFinError }),
      ),
    "auth.whoami": (_, options) =>
      guard(
        "auth.whoami",
        Effect.sync(() => {
          const principal = principalOf(options);
          return { principal, ...defaultBranchOf(principal), ...whoamiAuthor(principal, hooks) };
        }),
      ),
    "auth.revokeSelf": (_, options) => {
      const self = principalOf(options);
      // A device revokes itself through the one device path (5B Decision 24); its own connection answers, then closes.
      if (isDevice(self)) {
        return guard(
          "auth.revokeSelf",
          Effect.sync(() => {
            deviceAccess.revoke(self.id, {
              reason: "self",
              by: { kind: self.kind, id: self.id },
              except: { transport: connections.transport, clientId: options.client.id },
            });
            connections.link(options.client.id)?.closeAfterReply();
            return {};
          }),
        );
      }
      return guard(
        "auth.revokeSelf",
        revokeSelf(
          {
            audit,
            tickets,
            connections: everyConnection,
            ...(handshake.deps.revoke === undefined ? {} : { revoke: handshake.deps.revoke }),
            persist: () => credentials.persist(),
          },
          principalOf(options),
          {
            transport: connections.transport,
            clientId: options.client.id,
            closeAfterReply: () => connections.link(options.client.id)?.closeAfterReply(),
          },
        ),
      );
    },
    // The console's confirmations (Decision 30): a code for this connection only, which the
    // console sends itself once the person has confirmed.
    "console.challenge": (_, options) =>
      guard(
        "console.challenge",
        Effect.suspend(() => {
          const c = connections.get(options.client.id);
          // Every human principal (5B Decision 22): the console and paired devices.
          if (!mayChallenge(principalOf(options)) || c === undefined) {
            return Effect.fail(finError("INVALID_REQUEST", "console.challenge is for the server's console and paired devices", { tag: "console.challenge" }));
          }
          return Effect.succeed(issueChallenge(c));
        }),
      ),
    // The owner's audit log (5A Task 8, `server-admin.ts`).
    "auth.audit.list": (req) => guard("auth.audit.list", auditList(admin, req)),
    "auth.audit.purge": (req, options) => guard("auth.audit.purge", auditPurge(admin, req, principalOf(options), connections.transport)),
    // The owner's agent and MCP credentials (5A Task 9, `auth/credentials.ts`): revoking goes
    // the one revoke path (the store, tickets, connections and streams, writes in flight).
    "auth.credential.mint": (req, options) =>
      guard(
        "auth.credential.mint",
        Effect.try({
          try: () => {
            const minted = credentials.mint(principalOf(options), req);
            noteMinted(connections.get(options.client.id), minted.credential.id);
            return minted;
          },
          catch: toFinError,
        }),
      ),
    "auth.credential.list": ({ all }) => guard("auth.credential.list", Effect.sync(() => ({ credentials: credentials.list(all === true) }))),
    "auth.credential.revoke": ({ id }) =>
      guard(
        "auth.credential.revoke",
        Effect.sync(() => {
          const kind = credentials.kindOf(id);
          if (kind === undefined) return { revoked: false };
          return { revoked: revokeCredential(ownerRevoke, { kind, id }, { rpc: "auth.credential.revoke", reason: "owner" }).revoked };
        }),
      ),
    // A new `credential.master` (review of Tasks 8–9, M3): every credential ends with it.
    "auth.credential.rotateMaster": (_, options) =>
      guard("auth.credential.rotateMaster", Effect.try({ try: () => rotateMaster({ ...ownerRevoke, rotate: () => credentials.rotateMaster(randomBytes(KEY_BYTES)) }, principalOf(options), connections.transport), catch: toFinError })),
  });
};

// The auth feature (#230): the handshake's proof, tickets, the caller's principal, the typed
// confirmations, the owner's audit log and credentials (5A Tasks 6, 8 and 9), their rules and their
// streams (none). Payloads are in `auth.ts` and `credentials.ts`; pairing and devices are
// `rpc/device.ts`.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { AuditListPayload, AuditListSuccess, AuditPurgePayload, AuditPurgeSuccess, AuthProvePayload, AuthProveSuccess, AuthTicketPayload, AuthTicketSuccess, AuthWhoamiSuccess, ConsoleChallengeSuccess } from "../auth.ts";
import { CredentialListPayload, CredentialListSuccess, CredentialMintPayload, CredentialMintSuccess, CredentialRevokePayload, CredentialRevokeSuccess, CredentialRotateMasterPayload, CredentialRotateMasterSuccess } from "../credentials.ts";
import { FinError } from "../errors.ts";
import { EmptySuccess } from "../rpc-results.ts";
import type { RulesFor } from "./rule.ts";

export const RPCS = [
  // The handshake's second half (5A Decision 9): binds the hello's credential to the connection.
  Rpc.make("auth.prove", { payload: AuthProvePayload, success: AuthProveSuccess, error: FinError }),
  // 5A Task 6: one-time WebSocket tickets, the caller's principal, a credential revoking itself.
  Rpc.make("auth.ticket", { payload: AuthTicketPayload, success: AuthTicketSuccess, error: FinError }),
  Rpc.make("auth.whoami", { payload: Schema.Struct({}), success: AuthWhoamiSuccess, error: FinError }),
  Rpc.make("auth.revokeSelf", { payload: Schema.Struct({}), success: EmptySuccess, error: FinError }),
  Rpc.make("console.challenge", { payload: Schema.Struct({}), success: ConsoleChallengeSuccess, error: FinError }),
  // 5A Task 8: the owner's audit log.
  Rpc.make("auth.audit.list", { payload: AuditListPayload, success: AuditListSuccess, error: FinError }),
  Rpc.make("auth.audit.purge", { payload: AuditPurgePayload, success: AuditPurgeSuccess, error: FinError }),
  // 5A Task 9: the owner's agent and MCP credentials.
  Rpc.make("auth.credential.mint", { payload: CredentialMintPayload, success: CredentialMintSuccess, error: FinError }),
  Rpc.make("auth.credential.list", { payload: CredentialListPayload, success: CredentialListSuccess, error: FinError }),
  Rpc.make("auth.credential.revoke", { payload: CredentialRevokePayload, success: CredentialRevokeSuccess, error: FinError }),
  Rpc.make("auth.credential.rotateMaster", { payload: CredentialRotateMasterPayload, success: CredentialRotateMasterSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  "auth.prove": { scopes: ["public"] },
  "auth.ticket": { scopes: ["server.read"] },
  "auth.whoami": { scopes: ["server.read"] },
  // No id: a credential can revoke only itself.
  "auth.revokeSelf": { scopes: ["server.read"] },
  // The typed confirmations (Decision 30); the handler serves the human principals only
  // (`console` and, since 5B, `device`).
  "console.challenge": { scopes: ["auth.admin"], unconfirmed: "readOnly" },
  // 5A Task 8: the owner's audit log.
  "auth.audit.list": { scopes: ["auth.admin"], unconfirmed: "readOnly" },
  "auth.audit.purge": { scopes: ["auth.admin"] },
  // 5A Task 9: minting and revoking are the owner's, with a challenge code; listing reads only.
  "auth.credential.mint": { scopes: ["auth.admin"] },
  "auth.credential.list": { scopes: ["auth.admin"], unconfirmed: "readOnly" },
  "auth.credential.revoke": { scopes: ["auth.admin"] },
  // Review of Tasks 8–9, M3: a new `credential.master`, which ends every credential.
  "auth.credential.rotateMaster": { scopes: ["auth.admin"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];

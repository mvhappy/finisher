// How the plugin host commits a command's transaction as the live invoker (sp8b Task 9): it
// calls the chain's own `tx.commit` with the invoker's connection, so every stage applies as
// to the invoker's own commit (its credential, scopes, branch limits, write guard, author, the
// agent hooks), and passes `via` (and a dry run) beside the payload under a symbol only this
// process can set. A client's request is decoded from the wire and can carry no symbol, and the
// chain still strips any `via` from the payload (`client-via.ts`).

import type { Cursor, Generation } from "../../agent/read-cursors.ts";
import type { SeenStamp } from "../../chain/seen.ts";
import type { RunAuthorization } from "../../agent/egress-authorization.ts";

/** The channel's key on a handler call's options (the chain's `optionsOf` copies it). */
export const HOST_COMMIT: unique symbol = Symbol("finisherd.pluginHostCommit");

export interface HostCommit {
  readonly via: { readonly plugin: string; readonly command: string };
  /** Check everything and plan it in the store (judged as the commit would be); commit nothing. */
  readonly dryRun: boolean;
  /**
   * The transaction has no ops (a no-op, spec 8 §24.4): every stage applies as to a commit
   * (`dryRun` stays as asked, so 7B's `ask` still asks), then nothing reaches the store, which
   * would refuse it `INVALID_OP {field: ops}`; the answer is a dry run's, `{dryRun: true}`.
   */
  readonly empty?: boolean;
  /**
   * The invoker's read cursor as the host read it when the command was invoked, beside its
   * snapshot pin (arch D41, #303): the chain stamps the commit's `seenRev` from it instead of
   * reading the table again, so a read the agent makes while the plugin runs does not widen
   * what the command was invoked under. Set for an `agent` or `mcp` invoker only.
   */
  readonly seen?: { readonly branch: string; readonly cursor: Cursor | undefined };
  /**
   * A person's `seenRev` (the command's payload, in the tx): the generation it is judged at, the
   * payload's `seenGeneration` (#690), else the pinned snapshot's (arch D41, #634). A kept
   * invoker's is the chain's stamp.
   */
  readonly seenGeneration?: Generation;
  /**
   * The run's own authorization (8J Task 4 review, `egress-authorization.ts`): the command run
   * this commit is for already passed the egress rule, so the commit is not asked about it again.
   * Set by the host only, for exactly its job, principal, plugin version, command, project and branch.
   */
  readonly authorized?: RunAuthorization;
}

/** The plugin host's commit options of a `tx.commit` call, if it is one. */
export function hostCommitOf(options: object): HostCommit | undefined {
  return (options as { [HOST_COMMIT]?: HostCommit })[HOST_COMMIT];
}

/** `options` carrying `commit`. */
export function withHostCommit<O extends object>(options: O, commit: HostCommit): O & { readonly [HOST_COMMIT]: HostCommit } {
  return { ...options, [HOST_COMMIT]: commit };
}

/** What a `tx.commit` adds to the store's commit meta: the generation its `seenRev` was read at. */
export interface CommitMetaExtra {
  readonly seenGeneration?: Generation;
}

/**
 * What `tx.commit` sends to the store for `tx`: a client's without any `via`; the plugin
 * host's with its `via` (`plan`: the host's dry run, planned by the store); or, for the host's
 * empty transaction, nothing (`{dryRun: true}`). `meta`: the `seenGeneration` of the tx's
 * `seenRev`, from the chain's stamp (an `agent` or `mcp` principal) or, for a person's
 * command, the run payload's `seenGeneration`, else the host's pin (#690). A client's own `seenRev` (a person's `fin`) comes with the payload's
 * `seenGeneration`, which the handler adds beneath these (#303 Task 8).
 */
export function txToCommit(tx: unknown, options: object, stripVia: (tx: unknown) => unknown): { readonly dryRun: true } | { readonly tx: unknown; readonly plan: boolean; readonly meta: CommitMetaExtra } {
  const host = hostCommitOf(options);
  if (host?.empty === true) return { dryRun: true };
  const stamp = (options as { readonly seen?: SeenStamp }).seen;
  const seenGeneration = stamp?.seenGeneration ?? host?.seenGeneration;
  const [plan, meta] = [host?.dryRun === true, seenGeneration === undefined ? {} : { seenGeneration }];
  const clean = stripVia(tx);
  if (host === undefined || clean === null || typeof clean !== "object" || Array.isArray(clean)) return { tx: clean, plan, meta };
  return { tx: { ...(clean as Record<string, unknown>), via: { plugin: host.via.plugin, command: host.via.command } }, plan, meta };
}

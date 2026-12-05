// Compile-time only, read by the typecheck gate and loaded by nothing: the generated wire types
// (`generated/rpc.ts`, written from the schemas' trees by scripts/generate-page.mjs) against the
// types Effect derives from the same schemas. Two derivations of one thing: when they part, the
// generator wrote a type the schema does not have, and the constant below stops compiling, naming
// the RPCs.
// - Every RPC has its two types, and no other tag has any.
// - The error is exactly the encoded type of the schema the RPCs fail with.
// - A payload is exactly its schema's encoded type.
// - An answer is assignable to its schema's encoded type with arrays read-only (the page's are
//   always read-only): no member has a type the schema does not give it. The other direction is
//   not asked, so a member the schema lacks is not found here: a value kept as stored is any
//   object to Effect and typed here by the schema it is checked against, so that direction fails
//   by design. The generator's rules are held on fixtures (scripts/page-contracts-generate.test.mjs).
import type { Schema } from "effect";
import type { Rpc, RpcGroup } from "effect/rpc";
import type { FinError } from "../errors.ts";
import type { FinRpcs } from "../rpc.ts";
import type { WireError } from "./generated/error-details.ts";
import type { RpcPayloads, RpcSuccesses, RpcTag } from "./generated/rpc.ts";

type Rpcs = RpcGroup.Rpcs<typeof FinRpcs>;
type Of<T extends string> = Rpc.ExtractTag<Rpcs, T>;
type PayloadWire<T extends string> = Of<T> extends Rpc.Rpc<infer _Tag, infer P, infer _S, infer _E, infer _M> ? P["Encoded"] : never;
/** One element of the answer: a stream's success, else the success. */
type SuccessWire<T extends string> =
  Of<T> extends Rpc.Rpc<infer _Tag, infer _P, infer S, infer _E, infer _M> ? (S extends { readonly success: infer A extends Schema.Top } ? A["Encoded"] : S["Encoded"]) : never;
/** `A` with every array and member read-only. */
type Fixed<A> = A extends ReadonlyArray<infer E> ? (number extends A["length"] ? ReadonlyArray<Fixed<E>> : { readonly [K in keyof A]: Fixed<A[K]> }) : A extends object ? { readonly [K in keyof A]: Fixed<A[K]> } : A;

/**
 * Answers whose schema's own type is wider than what it checks: `kept` types every kept value as
 * an object, and `plugin.search` keeps a list.
 */
type KeptList = "plugin.search";

type TagsDiffer = Exclude<Rpcs["_tag"], RpcTag> | Exclude<RpcTag, Rpcs["_tag"]>;
type PayloadsDiffer = { [T in RpcTag]: [RpcPayloads[T]] extends [PayloadWire<T>] ? ([PayloadWire<T>] extends [RpcPayloads[T]] ? never : T) : T }[RpcTag];
type SuccessesDiffer = { [T in Exclude<RpcTag, KeptList>]: [RpcSuccesses[T]] extends [Fixed<SuccessWire<T>>] ? never : T }[Exclude<RpcTag, KeptList>];
/** `true` when no tag differs; else the tags, which `true` is not. */
type None<Tags> = [Tags] extends [never] ? true : Tags;

type ErrorWire = (typeof FinError)["Encoded"];
type ErrorDiffers = [WireError] extends [ErrorWire] ? ([ErrorWire] extends [WireError] ? never : "WireError") : "WireError";

export const everyRpcIsTyped: None<TagsDiffer> = true;
export const errorIsTheSchema: None<ErrorDiffers> = true;
export const payloadsAreTheSchemas: None<PayloadsDiffer> = true;
export const successesFitTheSchemas: None<SuccessesDiffer> = true;

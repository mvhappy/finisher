// Compile-time only, read by the typecheck gate and loaded by nothing: the generated wire types
// (`generated/rpc.ts`, written from the codec's trees by scripts/generate-page.mjs) against the
// types Effect derives from the same schemas. Two derivations of one thing: when they part, the
// generator wrote a type the schema does not have, and the constant below stops compiling, naming
// the RPCs.
// Effect has no type for what the transport's codec sends (`Schema.toCodecJson<S>["Encoded"]` is
// `Json`), so the codec's one rule that types can say is written here as `Sent`: `null` where the
// `Encoded` type has `undefined`. That the codec really does so is held on fixtures, through the
// codec itself (scripts/page-contracts-wire.test.mjs).
// "Exactly" below is `Same`: each type assignable to the other, and the same members at every
// depth, a union's members told apart by their literals. Its limit: an optional member added to
// one member of a union that no literal tells from another is not seen.
// - Every RPC has its two types, and no other tag has any.
// - The error is exactly `Sent` of the encoded type of the schema the RPCs fail with.
// - A payload is exactly `Written` of its schema's encoded type: the page's `undefined` is only
//   ever an optional member, which JSON leaves out, so a required member that takes anything is
//   anything but `undefined`. A payload that admits `undefined` anywhere else is written `null`
//   there by the generator, and shows here as a difference to decide on.
// - An answer is exactly `Sent` of its schema's encoded type, unless it holds a value kept as
//   stored or a stored record (`KeptAnswerTag`, which the generator writes where it types one).
//   Such an answer is only assignable to it: no member has a type the schema does not give it,
//   but a member the schema lacks is not found, for a kept value is any object to Effect and is
//   typed here by the schema it is checked against. What the generator writes there is held on
//   fixtures (scripts/page-contracts-generate.test.mjs).
import type { Schema } from "effect";
import type { Rpc, RpcGroup } from "effect/rpc";
import type { FinError } from "../errors.ts";
import type { FinRpcs } from "../rpc.ts";
import type { WireError } from "./generated/error-details.ts";
import type { KeptAnswerTag } from "./generated/kept-answers.ts";
import type { RpcPayloads, RpcSuccesses, RpcTag } from "./generated/rpc.ts";

type Rpcs = RpcGroup.Rpcs<typeof FinRpcs>;
type Of<T extends string> = Rpc.ExtractTag<Rpcs, T>;
type PayloadWire<T extends string> = Of<T> extends Rpc.Rpc<infer _Tag, infer P, infer _S, infer _E, infer _M> ? P["Encoded"] : never;
/** One element of the answer: a stream's success, else the success. */
type SuccessWire<T extends string> =
  Of<T> extends Rpc.Rpc<infer _Tag, infer _P, infer S, infer _E, infer _M> ? (S extends { readonly success: infer A extends Schema.Top } ? A["Encoded"] : S["Encoded"]) : never;
/**
 * `A` as the codec sends it: `null` where `A` has `undefined`, every array and member read-only
 * (the page's always are). A member is read through `Required`, which leaves an `undefined` the
 * schema wrote and drops the one that only says the key may be missing; a tuple's element is read
 * as it is, for there `Required` drops the schema's own too. A scalar is itself, asked first: an
 * open literal union's `string & {}` would else be read as an object.
 */
type Sent<A> = A extends undefined ? null : A extends string | number | boolean | null ? A : A extends ReadonlyArray<infer E> ? (number extends A["length"] ? ReadonlyArray<Sent<E>> : { readonly [K in keyof A]: Sent<A[K]> }) : A extends object ? { readonly [K in keyof A]: Sent<Required<A>[K]> } : A;
/**
 * `A` as the page may write it: a required member that takes anything (`unknown`) is anything but
 * `undefined`, since JSON would leave the key out and the server refuses it missing. An optional
 * member, a record's value and a list's element are as they are.
 */
type Written<A> = A extends string | number | boolean | null | undefined ? A : A extends ReadonlyArray<infer E> ? (number extends A["length"] ? ReadonlyArray<Written<E>> : { readonly [K in keyof A]: Written<A[K]> }) : A extends object ? { readonly [K in keyof A]: {} extends Pick<A, K> ? Written<A[K]> : unknown extends A[K] ? {} | null : Written<A[K]> } : A;
/**
 * `A` with every member required and every leaf the same but a literal: two types of one
 * `Members` have the same members at every depth. Each assignable to the other is not enough to
 * call two types the same, for an optional member only one of them has passes that both ways. A
 * literal stays itself, so that a union's member is compared with the member of the same
 * discriminant and not found among the others; beside `string` or `number` in its union (`Whole`,
 * an open literal union) it is a leaf like them.
 */
type Members<A, Whole = A> = A extends string ? (string extends Whole ? 0 : A) : A extends number ? (number extends Whole ? 0 : A) : A extends boolean | null | undefined ? 0 : A extends ReadonlyArray<infer E> ? (number extends A["length"] ? ReadonlyArray<Members<E>> : { readonly [K in keyof A]-?: Members<A[K]> }) : A extends object ? { readonly [K in keyof A]-?: Members<A[K]> } : 0;
/** Whether `A` and `B` are one type: each assignable to the other, and with the same members. */
type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? ([Members<A>] extends [Members<B>] ? ([Members<B>] extends [Members<A>] ? true : false) : false) : false) : false;

/** The one kept answer that is not even assignable: `kept` types every kept value as an object, and `plugin.search` keeps a list. */
type KeptList = "plugin.search";

type TagsDiffer = Exclude<Rpcs["_tag"], RpcTag> | Exclude<RpcTag, Rpcs["_tag"]>;
type PayloadsDiffer = { [T in RpcTag]: Same<RpcPayloads[T], Written<PayloadWire<T>>> extends true ? never : T }[RpcTag];
type SuccessesDiffer = { [T in Exclude<RpcTag, KeptAnswerTag>]: Same<RpcSuccesses[T], Sent<SuccessWire<T>>> extends true ? never : T }[Exclude<RpcTag, KeptAnswerTag>];
type KeptSuccessesDiffer = { [T in Exclude<KeptAnswerTag, KeptList>]: [RpcSuccesses[T]] extends [Sent<SuccessWire<T>>] ? never : T }[Exclude<KeptAnswerTag, KeptList>];
/** A tag in the generated list that is no RPC would exempt nothing and say so nowhere. */
type KeptUnknown = Exclude<KeptAnswerTag | KeptList, RpcTag> | Exclude<KeptList, KeptAnswerTag>;
/** `true` when no tag differs; else the tags, which `true` is not. */
type None<Tags> = [Tags] extends [never] ? true : Tags;

type ErrorWire = Sent<(typeof FinError)["Encoded"]>;
type ErrorDiffers = Same<WireError, ErrorWire> extends true ? never : "WireError";

export const everyRpcIsTyped: None<TagsDiffer> = true;
export const errorIsTheSchema: None<ErrorDiffers> = true;
export const payloadsAreTheSchemas: None<PayloadsDiffer> = true;
export const successesAreTheSchemas: None<SuccessesDiffer> = true;
export const keptSuccessesFitTheSchemas: None<KeptSuccessesDiffer> = true;
export const keptAnswersAreRpcs: None<KeptUnknown> = true;

// The comparison itself, on shapes no RPC has today: each constant stops compiling when its rule goes.
type Renamed = { readonly kind: "renamed"; readonly id: string };
type Added = { readonly kind: "added"; readonly id: string };
/** An optional member added to one member of a union is seen, though the union's other member has every key it had. */
export const sameSeesAMemberAddedInsideAUnion: Same<Renamed | (Added & { readonly note?: string }), Renamed | Added> = false;
/** An optional tuple element that may be `undefined` is sent as `null`, as the generator writes it. */
export const sentKeepsTheNullOfAnOptionalElement: Same<Sent<readonly [string, (number | undefined)?]>, readonly [string, (number | null)?]> = true;

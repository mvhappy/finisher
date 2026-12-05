// Regenerates the contracts' page-safe files, src/page/generated/*.ts (sp9 plan Task 5): what the
// client needs of the contracts as plain data and types, so that the page loads no `effect`.
//   rpc.ts            each RPC's payload and answer as the wire carries them, by tag
//   rules.ts          the scope vocabulary, who a rule admits, each RPC's rule as the page's
//                     `mayCall` reads it (src/page/may-call.ts), and the stream tags
//   kinds.ts          the node and approval kinds
//   client-context.ts `ClientContext` and its limits
//   error-details.ts  the error an RPC fails with, and each error code's details
//   kept-answers.ts   which answers hold a value kept as stored or a stored record: types only,
//                     outside the entry, read by the compile-time check (src/page/wire-check.ts)
// Types say what the wire carries, read from the codec the transport encodes with
// (page/emit-type.mjs): what the page receives has `null` where the server's value is
// `undefined`; what it sends keeps `undefined` where JSON leaves the key out. A rule's functions
// and the facts they read come from their source text (page/rule-source.mjs). A construct that
// cannot be written faithfully stops the run by name: nothing is approximated.
// `--out <dir>` writes under <dir> instead of the package, for the drift gate
// (scripts/check-generated-types.mjs). Deterministic; needs no network and no build.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { RpcSchema } from "effect/rpc";
import { CORE_TYPES, typeOf } from "./page/emit-type.mjs";
import { RULE_FUNCTIONS, sliceDeclarations, sliceRules } from "./page/rule-source.mjs";

const HEADER = `// Generated from the contracts' schemas and rules by packages/contracts/scripts/generate-page.mjs.
// Do not edit by hand: change the contract and run \`pnpm regen\`.
`;
const DIR = "src/page/generated";
/** A file's header, with the model types' import when a type in `body` names one (`T.<Name>`). */
const head = (body) => `${HEADER}${/\bT\.[A-Z]/.test(body) ? CORE_TYPES : ""}${body}`;

const text = (value) => JSON.stringify(value);
const list = (values) => `[${values.map(text).join(", ")}]`;
const nest = (type) => type.replaceAll("\n", "\n  ");
/** An interface's members, one a key. */
const members = (entries) => entries.map(([key, type]) => `  ${/^[A-Za-z_$][\w$]*$/.test(key) ? key : text(key)}: ${nest(type)};\n`).join("");

/** What one element of an RPC's answer is: a stream's success, else the success itself. */
const answerOf = (rpc) => (RpcSchema.isStreamSchema(rpc.successSchema) ? rpc.successSchema.success : rpc.successSchema);

/**
 * Each RPC's answer as the page receives it, in the contract's order: its tag, its type, and
 * whether the type holds a value kept as stored or a stored record. `options` are `typeOf`'s.
 */
export function answerTypes(rpcs, options) {
  return rpcs.map((rpc) => {
    const found = new Set();
    const type = typeOf(answerOf(rpc), `${rpc._tag} success`, { ...options, found });
    return { tag: rpc._tag, type, held: found.size > 0 };
  });
}

/** rpc.ts: `rpcs` are the contract's RPCs, in its order; `answers` their `answerTypes`; `options` are `typeOf`'s. */
export function rpcFile(rpcs, answers, options) {
  return head(`
/** Each RPC's payload as the page sends it. An optional member may be \`undefined\`: JSON leaves the key out. */
export interface RpcPayloads {
${members(rpcs.map((rpc) => [rpc._tag, typeOf(rpc.payloadSchema, `${rpc._tag} payload`, { ...options, sent: true })]))}}

/**
 * Each RPC's answer as the page receives it; for a stream, one element. Where the server's value
 * may be \`undefined\` the wire carries \`null\`, so an optional member is absent, null or its value.
 */
export interface RpcSuccesses {
${members(answers.map(({ tag, type }) => [tag, type]))}}

export type RpcTag = keyof RpcPayloads;
`);
}

/** kept-answers.ts: `answers` are the RPCs' `answerTypes`. */
export function keptAnswersFile(answers) {
  const held = answers.filter((answer) => answer.held).map(({ tag }) => `\n  | ${text(tag)}`);
  return `${HEADER}
/**
 * The RPCs whose answer holds a value kept as stored or a stored record. Effect types a kept
 * value as any object, and the page types it by the schema it is checked against, so the
 * compile-time comparison (../wire-check.ts) asks these answers one way and every other answer
 * both ways. Types only, and no part of the entry.
 */
export type KeptAnswerTag =${held.length === 0 ? " never" : held.join("")};
`;
}

/**
 * rules.ts. `rules` is every RPC's rule by tag, as the server holds it; `sliced` its functions'
 * source (`sliceRules`); `facts` the declarations a rule function's `facts` are typed by. A rule
 * function the source does not show, or one the server does not hold, is refused: the page would
 * answer without it.
 */
export function rulesFile({ scopes, humanOnly, principalKinds, who, rules, streams, sliced, facts }) {
  const entries = Object.entries(rules).map(([tag, rule]) => {
    const parts = [`scopes: ${list(rule.scopes)}`];
    if (rule.only !== undefined) parts.push(`only: ${text(rule.only)}`);
    for (const name of RULE_FUNCTIONS) {
      const source = sliced.rules.get(tag)?.[name];
      if ((typeof rule[name] === "function") !== (source !== undefined)) throw new Error(`PAGE_RULE_SOURCE_MISMATCH ${text(tag)}.${name}: the rule and its source disagree on whether it has one`);
      if (source !== undefined) parts.push(`${name}: ${source}`);
    }
    return `  ${text(tag)}: { ${parts.join(", ")} },\n`;
  });
  const unknown = [...sliced.rules.keys()].filter((tag) => !Object.hasOwn(rules, tag));
  if (unknown.length > 0) throw new Error(`PAGE_RULE_SOURCE_MISMATCH ${unknown.map(text).join(", ")}: in the source, not among the rules`);
  return `${HEADER}import type { RpcPayloads, RpcTag } from "./rpc.ts";

/** The closed scope vocabulary (src/scope-names.ts). */
export const SCOPES = ${list(scopes)} as const;
export type Scope = (typeof SCOPES)[number];

/** Scopes only a person holds. */
export const HUMAN_ONLY: ReadonlySet<Scope> = new Set<Scope>(${list(humanOnly)});

export const PRINCIPAL_KINDS = ${list(principalKinds)} as const;
export type PrincipalKind = (typeof PRINCIPAL_KINDS)[number];

/** Who a rule admits whatever scopes they hold (\`only\`), by name: the kinds (src/principal-is.ts \`RULE_WHO\`). */
export const RULE_WHO = {
${Object.entries(who).map(([name, kinds]) => `  ${name}: ${list(kinds)},\n`).join("")}} as const satisfies Record<string, ReadonlyArray<PrincipalKind>>;
export type RuleWho = keyof typeof RULE_WHO;

${facts.join("\n\n")}

/** What the page's \`mayCall\` reads of RPC \`T\`'s rule; its functions are the server's own text, over the wire payload. */
export interface PageRule<T extends RpcTag> {
  readonly scopes: ReadonlyArray<Scope>;
  readonly only?: RuleWho;
  readonly escalate?: (payload: RpcPayloads[T], facts: RuleFacts) => ReadonlyArray<Scope>;
  readonly deviceOnly?: (payload: RpcPayloads[T]) => boolean;
}

${[...sliced.helpers.values()].map((helper) => `${helper}\n\n`).join("")}/** Every RPC's rule, by tag. */
export const RPC_RULES: { readonly [T in RpcTag]: PageRule<T> } = {
${entries.join("")}};

/** The RPCs whose answer is a stream. */
export const STREAM_TAGS: ReadonlyArray<RpcTag> = ${list(streams)};
`;
}

export function kindsFile({ nodeKinds, approvalKinds }) {
  return `${HEADER}
/** The node kinds this build knows; an answer may carry a newer one (arch D39). */
export const NODE_KINDS = ${list(nodeKinds)} as const;
export type KnownNodeKind = (typeof NODE_KINDS)[number];
export type NodeKind = KnownNodeKind | (string & {});

/** The approval kinds this build knows; an answer may carry a newer one. */
export const APPROVAL_KINDS = ${list(approvalKinds)} as const;
export type KnownApprovalKind = (typeof APPROVAL_KINDS)[number];
export type ApprovalKind = KnownApprovalKind | (string & {});
`;
}

export function clientContextFile({ schema, selectionMax, idMax }) {
  return `${HEADER}
/** What the person's editor shows when they send a prompt (src/client-context.ts): ids only. */
export type ClientContext = ${typeOf(schema, "ClientContext", { sent: true })};

/** The most entries a selection carries, and the longest id. */
export const CLIENT_SELECTION_MAX = ${text(selectionMax)};
export const CLIENT_ID_MAX = ${text(idMax)};
`;
}

/**
 * The one schema every RPC that can fail fails with (`undefined` when none can). The page has one
 * error type, so an RPC that names another schema is refused by its tag.
 */
export function sharedError(rpcs) {
  let shared;
  for (const rpc of rpcs) {
    if (rpc.errorSchema.ast._tag === "Never") continue;
    shared ??= rpc.errorSchema;
    if (rpc.errorSchema !== shared) throw new Error(`PAGE_ERROR_NOT_SHARED ${text(rpc._tag)} fails with another error than the RPCs before it: the page has one error type`);
  }
  return shared;
}

/**
 * error-details.ts: `codes` are every code; `schemas` the typed codes' details (an untyped code's
 * details are any object); `error` the schema the RPCs fail with (`sharedError`).
 */
export function errorDetailsFile({ codes, schemas, error }) {
  const untyped = "{\n  readonly [key: string]: unknown;\n}";
  return head(`
/**
 * An error as the wire carries it (src/errors.ts). \`code\` is open: a newer server or a plugin
 * may send one this build does not know. \`details\` are \`ErrorDetails[code]\` for a code it does.
 * \`fix\` and \`class\` are absent, or \`null\` when the server set them to \`undefined\`.
 */
export type WireError = ${error === undefined ? "never" : typeOf(error, "the RPCs' error")};

/** Each code's details, by code, as the wire carries them (an untyped code's are any object). */
export interface ErrorDetails {
${members(codes.map((code) => [code, Object.hasOwn(schemas, code) ? typeOf(schemas[code], `${code} details`) : untyped]))}}
`);
}

/** The generated files, by path in the package, from the contract as it stands in `pkg`. */
export async function generate(pkg) {
  const src = (path) => import(join(pkg, "src", path));
  const read = (path) => readFileSync(join(pkg, "src", path), "utf8");
  const index = await src("generated/rpc-index.ts");
  const features = [...read("generated/rpc-index.ts").matchAll(/ from "\.\.\/(rpc\/[^"]+)"/g)].map(([, path]) => path);
  const { SCOPES, HUMAN_ONLY } = await src("scope-names.ts");
  const { RULE_WHO } = await src("principal-is.ts");
  const { PrincipalKind } = await src("auth.ts");
  const { KnownNodeKind } = await src("agent-events.ts");
  const { ApprovalKindSchema } = await src("generated/schemas.ts");
  const context = await src("client-context.ts");
  const errors = await src("generated/errors.ts");
  // The model types a stored record may be typed by: what @finisher/core-types exports.
  const model = readFileSync(join(pkg, "../core-types/src/generated/index.ts"), "utf8");
  const modelTypes = new Set([...model.matchAll(/^export (?:type|interface) (\w+)/gm)].map(([, name]) => name));
  const answers = answerTypes(index.FEATURE_RPCS, { modelTypes });
  return {
    [`${DIR}/rpc.ts`]: rpcFile(index.FEATURE_RPCS, answers, { modelTypes }),
    [`${DIR}/kept-answers.ts`]: keptAnswersFile(answers),
    [`${DIR}/rules.ts`]: rulesFile({
      scopes: SCOPES,
      humanOnly: SCOPES.filter((scope) => HUMAN_ONLY.has(scope)),
      principalKinds: PrincipalKind.literals,
      who: Object.fromEntries(Object.entries(RULE_WHO).map(([name, { kinds }]) => [name, kinds])),
      rules: index.FEATURE_RULES,
      streams: index.FEATURE_STREAMS,
      sliced: sliceRules(read, features),
      facts: sliceDeclarations(read("rpc/rule.ts"), "rpc/rule.ts", ["BranchField", "RuleFacts"]),
    }),
    [`${DIR}/kinds.ts`]: kindsFile({ nodeKinds: KnownNodeKind.literals, approvalKinds: ApprovalKindSchema.literals }),
    [`${DIR}/client-context.ts`]: clientContextFile({ schema: context.ClientContext, selectionMax: context.CLIENT_SELECTION_MAX, idMax: context.CLIENT_ID_MAX }),
    [`${DIR}/error-details.ts`]: errorDetailsFile({ codes: Object.keys(errors.ERROR_CLASS), schemas: errors.ERROR_DETAILS_SCHEMA, error: sharedError(index.FEATURE_RPCS) }),
  };
}

if (import.meta.main) {
  const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const i = process.argv.indexOf("--out");
  const out = i === -1 ? pkg : resolve(process.argv[i + 1]);
  try {
    for (const [path, content] of Object.entries(await generate(pkg))) {
      mkdirSync(dirname(join(out, path)), { recursive: true });
      writeFileSync(join(out, path), content);
    }
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}

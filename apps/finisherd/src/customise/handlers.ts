// The customise RPCs' handlers (8I Task 10; plugins-first-class §4.8), over the layer sources and
// the layer writer; `rpc.ts` wires them to the server's handler context.
//
// - **Who is asking** is decided here, by name (`principal-is.ts` `isPerson`, as
//   `check-principal-kind.mjs` requires): a person sees every key with its provenance, what did not
//   apply (`ignored`) and the layers that did not read (`problems`); any other caller (`audience:
//   agent`) sees only agent-visible keys, plugin settings marked `agentVisible`, each with its
//   layer's name and nothing more, and for names only the kinds an agent uses in a command, as ids
//   and titles (fc §4.8).
// - **Effects and LUTs**, which fc §4.8 also lists for agents, are not listed: they have no alias
//   kind and no registry yet (this host consumes no `effects` or `luts` contributions: no
//   `HOST_FEATURES` row), so there is nothing in reach to list. Their kinds join `customise.names`
//   with the sub-project that consumes them.
// - **Writes are a person's.** The chain refuses `settings.admin` to anyone else (human-only); the
//   handler refuses a non-person again (`SCOPE_DENIED {reason: humanOnly}`) before it reads
//   anything. Each write is audited `customise.set {layer, key, projectId?}`, with the value only
//   for an unguarded key whose value is a boolean, a number or a ref, never a free string.
// - **Pins** (Task 13): a write of `profiles.active` or `ui.keymap` calls `pinned`, the hook
//   point where the profiles' and keymap's content hashes will be recorded.

import { auditDetailsValid, type FinError, isPerson, type Principal } from "@finisher/contracts";
import type { AliasKind } from "@finisher/core-types";
import { Effect } from "effect";
import type { AuditInput } from "../control/audit.ts";
import { finError, toFinError } from "../errors.ts";
import type { LayerProblem } from "./local-packs.ts";
import { listNames } from "./names.ts";
import { resolveValues } from "./resolve.ts";
import { checkSet, type SetAsk } from "./set-check.ts";
import type { LayerSources } from "./sources.ts";
import type { Audience, CustomiseLayer, Ignored, Resolved } from "./types.ts";
import type { LayerWriter } from "./write.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface CustomiseHandlerDeps {
  readonly guard: Guard;
  readonly sources: Pick<LayerSources, "build">;
  readonly writer: Pick<LayerWriter, "write">;
  readonly principalOf: (options: object) => Principal;
  readonly audit: { append(input: AuditInput): void };
  /** Task 13's hook point: a write of a pinned key (`profiles.active`, `ui.keymap`). */
  readonly pinned?: (w: { readonly layer: string; readonly projectId?: string; readonly key: string; readonly value: unknown }) => void;
}

const PINNED_KEYS: ReadonlySet<string> = new Set(["profiles.active", "ui.keymap"]);

const audienceOf = (p: Principal): Audience => (isPerson(p) ? "person" : "agent");
const json = (v: unknown): string => JSON.stringify(v === undefined ? null : v);

function valueOut(key: string, r: Resolved) {
  return {
    key,
    valueJson: json(r.value),
    layer: r.layer,
    ...(r.profile === undefined ? {} : { profileId: r.profile }),
    ...(r.plugin === undefined ? {} : { plugin: r.plugin }),
    ...(r.locked === true ? { locked: true as const } : {}),
    ...(r.overrides === undefined ? {} : { overrides: r.overrides.map((o) => ({ layer: o.layer, valueJson: json(o.value) })) }),
  };
}

const ignoredOut = (i: Ignored) => ({ layer: i.layer, ...(i.key === undefined ? {} : { key: i.key }), ...(i.profile === undefined ? {} : { profileId: i.profile }), reason: i.reason });
const problemOut = (p: LayerProblem) => ({ layer: p.layer as CustomiseLayer, reason: p.reason, ...(p.code === undefined ? {} : { code: p.code }), message: p.message });

export function customiseHandlers(d: CustomiseHandlerDeps) {
  const build = (projectId: string | undefined) => Effect.tryPromise({ try: () => d.sources.build(projectId), catch: toFinError });

  return {
    "customise.get": ({ projectId, keys }: { projectId?: string; keys?: ReadonlyArray<string> }, options: object) =>
      d.guard(
        "customise.get",
        Effect.gen(function* () {
          const audience = audienceOf(d.principalOf(options));
          const { snapshot, problems } = yield* build(projectId);
          const r = resolveValues(snapshot, { ...(projectId === undefined ? {} : { projectId }), ...(keys === undefined ? {} : { keys }), audience });
          const values = Object.entries(r.values)
            .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
            .map(([key, v]) => (audience === "person" ? valueOut(key, v) : { key, valueJson: json(v.value), layer: v.layer }));
          if (audience === "agent") return { values };
          return { values, ...(r.ignored.length === 0 ? {} : { ignored: r.ignored.map(ignoredOut) }), ...(problems.length === 0 ? {} : { problems: problems.map(problemOut) }) };
        }),
      ),

    "customise.names": ({ projectId, kind }: { projectId?: string; kind: AliasKind }, options: object) =>
      d.guard(
        "customise.names",
        Effect.gen(function* () {
          const audience = audienceOf(d.principalOf(options));
          const { snapshot } = yield* build(projectId);
          const listing = listNames(snapshot, kind, audience);
          const definitions = listing.definitions.map((x) => ({ id: x.id, ...(x.title === undefined ? {} : { title: x.title }), ...(audience === "person" && x.layer !== undefined ? { layer: x.layer } : {}) }));
          if (audience === "agent" || listing.shorts === undefined) return { kind, definitions };
          const shorts = listing.shorts.map((s) =>
            "candidates" in s.resolves
              ? { name: s.name, candidates: [...s.resolves.candidates] }
              : { name: s.name, id: s.resolves.id, nameStep: s.resolves.step, ...(s.resolves.layer === undefined ? {} : { layer: s.resolves.layer }), ...(s.resolves.profile === undefined ? {} : { profileId: s.resolves.profile }) },
          );
          return { kind, definitions, shorts };
        }),
      ),

    "customise.set": (ask: SetAsk, options: object) =>
      d.guard(
        "customise.set",
        Effect.gen(function* () {
          const p = d.principalOf(options);
          if (!isPerson(p)) {
            return yield* Effect.fail(finError("SCOPE_DENIED", "only a person changes customisation", { tag: "customise.set", scopes: ["settings.admin"], principal: p.kind, reason: "humanOnly" }, "ask a person to set it (`finisherd customise set`)"));
          }
          const forProject = ask.layer === "local" || ask.layer === "project";
          const { snapshot } = yield* build(forProject ? ask.projectId : undefined);
          const checked = yield* Effect.try({ try: () => checkSet(snapshot, ask), catch: toFinError });
          const written = yield* Effect.tryPromise({ try: () => d.writer.write(checked, ask.projectId, snapshot.packs, p.id), catch: toFinError });
          const removed = checked.value === null;
          if (PINNED_KEYS.has(ask.key)) d.pinned?.({ layer: checked.layer, ...(ask.projectId === undefined ? {} : { projectId: ask.projectId }), key: ask.key, value: checked.value });
          const base = {
            rpc: "customise.set",
            layer: checked.layer,
            key: ask.key,
            ...(ask.projectId === undefined ? {} : { projectId: ask.projectId }),
            ...(removed ? { removed: true as const } : {}),
            ...(written.customiseHash === undefined ? {} : { customiseHash: written.customiseHash }),
            ...(written.trustMoved === undefined ? {} : { trustMoved: written.trustMoved }),
          };
          const withValue = !removed && !checked.guarded && checked.auditable ? { ...base, value: checked.value } : base;
          // A value the row's schema does not take (an enum word outside the ref grammar) is left out, never the row.
          const details = withValue !== base && auditDetailsValid("customise.set", withValue) ? withValue : base;
          d.audit.append({ kind: "customise.set", principal: { kind: p.kind, id: p.id }, outcome: "ok", details });
          return {
            layer: checked.layer,
            key: ask.key,
            ...(ask.projectId === undefined ? {} : { projectId: ask.projectId }),
            ...(removed ? { removed: true as const } : {}),
            ...(written.customiseHash === undefined ? {} : { customiseHash: written.customiseHash }),
            ...(written.trustMoved === undefined ? {} : { trustMoved: written.trustMoved }),
          };
        }),
      ),
  };
}

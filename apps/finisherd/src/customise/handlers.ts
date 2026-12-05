// The customise RPCs' handlers (8I Task 10; plugins-first-class §4.8), over the layer sources and
// the layer writer; `rpc.ts` wires them to the server's handler context.
//
// - **Who is asking** is the chain's question (`presentOf`: `principal.ts` `personPresent` over the
//   call's origin, as the human-only rules ask it; `check-principal-kind.mjs`): a person present sees
//   every key with its provenance, what did not apply (`ignored`) and the layers that did not read
//   (`problems`); any other caller (`audience: agent`: an agent, an MCP client, `fin` on `local.key`
//   though it carries the owner's subject, a person's key used from an agent's process) sees only agent-visible keys, plugin settings marked `agentVisible`, each with its
//   layer's name and nothing more, and for names only the kinds an agent uses in a command, as ids
//   and titles (fc §4.8).
// - **Effects and LUTs**, which fc §4.8 also lists for agents, are not listed. Plugin ones have no
//   registry: this host consumes no `effects` or `luts` contribution (no `HOST_FEATURES` row). The
//   built-in effect kinds (fc §2.4: `colorAdjust`, `lut`, `blur` and 6C's audio `eq`, `compressor`,
//   `gate`, `deEsser`) are `fin-core`'s `params::effect_kinds()`, which reaches finisherd neither
//   through fin-node nor through a generated mirror; they are bare kernel kind names an agent
//   passes to `effect.add`, not definitions a short name resolves to. No 8I task adds them: the
//   kinds join `customise.names` with the sub-project that consumes plugin `effects` and `luts`,
//   which mirrors the built-ins beside them (a `pnpm regen` emitter, as `customise-keys.mjs`).
// - **Writes are a person's.** The chain refuses `settings.admin` to anyone else (human-only); the
//   handler refuses a caller with no person present again (`SCOPE_DENIED {reason: humanOnly}`)
//   before it reads anything. One narrower rule (sub-project 9 plan decision P6): the chain waives
//   `settings.admin` for a personal key at the `user` layer sent by a person's own device
//   (`chain/authorize.ts` `waivedScopes`, `principal.ts` `personsOwnDevice`); the handler's own
//   check stands for it too, and `set-check.ts` keeps a personal key in the `user` layer and under
//   its cap. Each write is audited `customise.set {layer, key, projectId?}`, with the value only
//   for an unguarded key whose value is a boolean, a number or a ref, never a free string. A
//   personal key set to the value its layer already holds writes nothing and is not audited
//   (`write.ts` `unchanged`).
// - **The settings file is its administrator's to see.** The `user` layer is a key of the server's
//   `settings.json`. A holder of `settings.admin` is told every failure of a write whole: the file's
//   path and why. A caller without the scope (only a personal write gets this far without it) is
//   told nothing by default: every failure that leaves `customise.set`, a thrown defect included,
//   is made again from fixed words unless its code is listed as one this feature's own checks make
//   from the request (`withoutSettingsFile`). What is withheld is written to the server's log
//   (`withheldLine`), so whoever administers the server can see why the write failed.
// - **Pins** (Task 13): a write of `profiles.active` or `ui.keymap` calls `pinned`, the hook
//   point where the profiles' and keymap's content hashes will be recorded.

import { auditDetailsValid, type FinError, type Principal } from "@finisher/contracts";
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
import type { LayerWriter, Written } from "./write.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface CustomiseHandlerDeps {
  readonly guard: Guard;
  readonly sources: Pick<LayerSources, "build" | "declared">;
  readonly writer: Pick<LayerWriter, "write">;
  readonly principalOf: (options: object) => Principal;
  /** Whether a person is present on the call (`principal.ts` `personPresent` with the chain's origin; fails closed). */
  readonly presentOf: (options: object) => boolean;
  /** The folder the chain authorized for a closed project (`RuleFacts.indexedDirs`): read there, never looked up again. */
  readonly authorizedDir?: (options: object, projectId: string) => string | undefined;
  readonly audit: { append(input: AuditInput): void };
  /** The server's log, at warning level: what a caller without `settings.admin` was not told. */
  readonly log: (message: string) => void;
  /** Task 13's hook point: a write of a pinned key (`profiles.active`, `ui.keymap`). */
  readonly pinned?: (w: { readonly layer: string; readonly projectId?: string; readonly key: string; readonly value: unknown }) => void;
}

const PINNED_KEYS: ReadonlySet<string> = new Set(["profiles.active", "ui.keymap"]);

/**
 * The refusals a caller without `settings.admin` is told whole: each is made by this feature's own
 * checks from the request alone (`set-check.ts`, the handler's presence check), in fixed words
 * with the caller's own key and the row's numbers, so it carries no path and nothing a file holds,
 * and the caller needs it to correct the request. A code is listed here only once that is known
 * of every place that makes it on this call's path.
 */
const TOLD_WHOLE: ReadonlySet<string> = new Set(["SCOPE_DENIED", "CUSTOMISE_LOCKED", "CUSTOMISE_VALUE_TOO_LARGE"]);
/** `INVALID_REQUEST` is every check's code, so it is listed by reason: the request's own faults (`set-check.ts`) and the write queue's (`write.ts`). */
const TOLD_WHOLE_INVALID: ReadonlySet<string> = new Set(["invalidValue", "notForLayer", "busy", "cancelled"]);

/**
 * `e` as a caller without `settings.admin` is told it: withheld by default. A refusal on the lists
 * above passes as it is. Three that come from the server's settings file keep their code, since
 * the caller acts on it (wait, retry, send less), and are made again from fixed words: such a
 * refusal names the file's absolute path, and may quote the file (a parser's message does) or a
 * Node error that names it. Every other failure, whatever its code (one added later included), is
 * an `INTERNAL` in fixed words: its message is whatever was thrown.
 *
 * This covers the write. The read is the path that remains (#1247, older than this rule):
 * `customise.get` answers a layer file that does not read as a `problem` with the file's absolute
 * path and why, to any person present who holds the read scopes, `settings.admin` or not.
 */
function withoutSettingsFile(e: FinError): FinError {
  const d = e.details as { readonly reason?: unknown; readonly section?: unknown; readonly max?: unknown } | null;
  if (TOLD_WHOLE.has(e.code) || (e.code === "INVALID_REQUEST" && typeof d?.reason === "string" && TOLD_WHOLE_INVALID.has(d.reason))) return e;
  const admin = "ask whoever administers this server";
  if (e.code === "SETTINGS_INVALID") return finError("SETTINGS_INVALID", "the server's settings file cannot be updated as it stands", { reason: "unreadable" }, `${admin} to repair its settings file`);
  if (e.code === "SETTINGS_WRITE_FAILED") return finError("SETTINGS_WRITE_FAILED", "the server's settings file could not be written", { file: "settings.json" }, `retry; if it fails again, ${admin}`);
  if (e.code === "INVALID_REQUEST" && d?.reason === "fileFull" && typeof d.section === "string" && typeof d.max === "number") {
    return finError("INVALID_REQUEST", "the server's settings file is full: the value does not fit", { field: "value", reason: "fileFull", section: d.section, max: d.max }, `send a smaller value, or ${admin} to remove other settings`);
  }
  return finError("INTERNAL", "customise.set failed inside the server", {}, `retry; if it fails again, ${admin}`);
}

/** The most of a withheld refusal one log line holds: a caller can make the server write such a line at will. */
const WITHHELD_MAX = 2048;

/**
 * The log line for a refusal that was withheld from `who`: its code, the key asked for, who asked,
 * and the refusal as it was made (its message and details: the file's path and why), on one line.
 * Never the value of the write: it is not given to this function, and no refusal on this path
 * quotes it.
 */
function withheldLine(who: Pick<Principal, "kind" | "id"> | undefined, key: string, e: FinError): string {
  const made = JSON.stringify({ message: e.message, details: e.details });
  const caller = who === undefined ? "a caller not yet known" : `${who.kind} ${who.id}`;
  return `finisherd: customise.set: ${caller} was not told why ${JSON.stringify(key)} was not set: ${e.code} ${made.length > WITHHELD_MAX ? `${made.slice(0, WITHHELD_MAX)}…` : made}`;
}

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
  const build = (projectId: string | undefined, options?: object) => {
    const dir = projectId === undefined || options === undefined ? undefined : d.authorizedDir?.(options, projectId);
    return Effect.tryPromise({ try: () => d.sources.build(projectId, dir === undefined ? {} : { dir }), catch: toFinError });
  };

  return {
    "customise.get": ({ projectId, keys }: { projectId?: string; keys?: ReadonlyArray<string> }, options: object) =>
      d.guard(
        "customise.get",
        Effect.gen(function* () {
          const audience: Audience = d.presentOf(options) ? "person" : "agent";
          const { snapshot, problems } = yield* build(projectId, options);
          const r = resolveValues(snapshot, { ...(projectId === undefined ? {} : { projectId }), ...(keys === undefined ? {} : { keys }), audience });
          // A value longer than an answer carries is ignored at its own layer by the resolver (`tooLarge`),
          // so a valid weaker or stronger one still answers.
          const values = Object.entries(r.values)
            .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
            .map(([key, v]) => (audience === "person" ? valueOut(key, v) : { key, valueJson: json(v.value), layer: v.layer }));
          if (audience === "agent") return { values };
          const ignored = r.ignored;
          return { values, ...(ignored.length === 0 ? {} : { ignored: ignored.map(ignoredOut) }), ...(problems.length === 0 ? {} : { problems: problems.map(problemOut) }) };
        }),
      ),

    "customise.names": ({ projectId, kind }: { projectId?: string; kind: AliasKind }, options: object) =>
      d.guard(
        "customise.names",
        Effect.gen(function* () {
          const audience: Audience = d.presentOf(options) ? "person" : "agent";
          const { snapshot } = yield* build(projectId, options);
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
        Effect.suspend(() => {
          // What the caller is told of a failure: all of it with `settings.admin`; else, and until the
          // principal is known, nothing of the settings file (`withoutSettingsFile`).
          let admin = false;
          let who: Principal | undefined;
          const set = Effect.gen(function* () {
            const p = d.principalOf(options);
            who = p;
            admin = p.scopes.includes("settings.admin");
            if (!d.presentOf(options)) {
              return yield* Effect.fail(finError("SCOPE_DENIED", "only a person changes customisation", { tag: "customise.set", scopes: ["settings.admin"], principal: p.kind, reason: "humanOnly" }, "ask a person to set it (`finisherd customise set`)"));
            }
            const forProject = ask.layer === "local" || ask.layer === "project";
            // The project's folder as the chain captured it: the snapshot and the queued write both use it.
            const dir = forProject && ask.projectId !== undefined ? d.authorizedDir?.(options, ask.projectId) : undefined;
            const { snapshot } = yield* Effect.tryPromise({ try: () => d.sources.build(forProject ? ask.projectId : undefined, dir === undefined ? {} : { dir }), catch: toFinError });
            // Declarations of every installed plugin, a switched-off one's too: its keys stay its own to edit or remove.
            const declared = yield* Effect.tryPromise({ try: () => d.sources.declared(), catch: toFinError });
            const checked = yield* Effect.try({ try: () => checkSet(snapshot, ask, declared), catch: toFinError });
            const removed = checked.value === null;
            const details = (written: Written) => {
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
              return withValue !== base && auditDetailsValid("customise.set", withValue) ? withValue : base;
            };
            const principal = { kind: p.kind, id: p.id };
            // The write's audit (and Task 13's pins) run in the write's own turn (`write.ts` `WriteRun`):
            // a write that started is audited even if its caller has left; one still queued when the
            // caller leaves (`signal`, aborted by the interruption) never starts. A write whose outcome
            // cannot be known (`late`: it may still land) is audited `unknown`, never `ok`.
            const commit = (written: Written) => {
              if (PINNED_KEYS.has(ask.key)) d.pinned?.({ layer: checked.layer, ...(ask.projectId === undefined ? {} : { projectId: ask.projectId }), key: ask.key, value: checked.value });
              d.audit.append({ kind: "customise.set", principal, outcome: "ok", details: details(written) });
            };
            const unknown = () => d.audit.append({ kind: "customise.set", principal, outcome: "unknown", details: details({}) });
            const written = yield* Effect.tryPromise({ try: (signal) => d.writer.write(checked, ask.projectId, snapshot.packs, p.id, { signal, commit, unknown, ...(dir === undefined ? {} : { dir }) }), catch: toFinError });
            return {
              layer: checked.layer,
              key: ask.key,
              ...(ask.projectId === undefined ? {} : { projectId: ask.projectId }),
              ...(removed ? { removed: true as const } : {}),
              ...(written.customiseHash === undefined ? {} : { customiseHash: written.customiseHash }),
              ...(written.trustMoved === undefined ? {} : { trustMoved: written.trustMoved }),
            };
          });
          // The whole call, not some of its steps: a defect (`guard` would answer it `INTERNAL` with
          // whatever was thrown) and every refusal pass through the one decision.
          return set.pipe(
            Effect.catchDefect((defect) => Effect.fail(toFinError(defect))),
            Effect.mapError((e) => {
              if (admin) return e;
              const told = withoutSettingsFile(e);
              if (told !== e) {
                try {
                  d.log(withheldLine(who, ask.key, e));
                } catch {
                  // A log that fails changes nothing of the answer: the caller is told `told`, never the failure of the log.
                }
              }
              return told;
            }),
          );
        }),
      ),
  };
}

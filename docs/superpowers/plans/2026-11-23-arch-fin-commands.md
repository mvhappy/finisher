# Arch D54: the `fin` command registry as the contract — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Scope.** Arch D54 (owner, 2026-11-19; Gitea #325): the command registry is the single source of `fin`'s contract: a stable id per command, optional aliases with a deprecation window, a declared output schema checked in tests, and a gate that fails on a rename without an alias. Designed together with `2026-11-23-arch-errors.md` (arch D51): the same mechanism, Rust rows in per-feature modules → a JSON export → generated or decoded TypeScript in `@finisher/contracts`, drift-gated.

**Where it sits in 7G.** D54 is "built as part of 7G", but the 7G plan (`2026-11-17-sub-project-7g-workspace-and-full-fin.md`, revision 2) has no task for it. This plan is **7G's Batch F**: after Batch E, before Close (7G Tasks 15–17), so 7G's e2e and "spec as built" tasks cover it. 7G as read on 2026-11-23 (from its *As built* notes and the registry's rows; the 7G handoff file is the authority): built are Tasks 1–4 and 6–10 (`registry_agent.rs` holds `apply`, `asset.update`, `context`, `budget`, `note`, `guide`; the `composable` flag, `lines.rs`, model 8 and the placing of files exist); **open** are Task 5 (paper edits, waits for 8C), 11 (`workspace ls|gc`), 12 (drafts bin), 13 (`jobs.submit` in the modes), 14, and Close 15–17. Nothing here redoes a 7G task: 7G gave the registry `mutates` and `composable`, the `registry_agent.rs` table and its flags test; ids, aliases, output schemas and the gate are new.

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #325 | D54 | `arch-325-command-ids` | code (`fin`: ids, aliases, the ledger, the rename gate) |
| 2 | #325 | D54 | `arch-325-alias-resolution` | code (server: persisted references resolve through aliases) |
| 3 | #325 | D54, D39 | `arch-325-output-schemas` | code (declared outputs, the check, the export, the ratchet) |
| 4a–4d | #325 | D54 | `arch-325-outputs-<group>` | code (typed outputs per command group, parallel) |
| 5 | #325 | D54 | `arch-325-tool-names` | code (the tool-name mapping and its gate; no consumer yet) |
| 6 | #325, #230 | D54 | `arch-325-registry-modules` | refactor (one module per feature holds a command's whole row) |

Each branch starts from `sp4c-edit-breadth` after its predecessors merged, unless stated.

**Spec.** Arch §2 D54, D16, D39, §4 rule 6, §9 item 12; agent spec §4.3 (`fin mcp`, deferred), §6.2 (roles), §7.2–§7.3 (rules, remembered approvals), §9.3 (hook `match`), §11.2, §12.3 (attribution), §14 (eval oracles); plugins-first-class spec §3.8–§3.9 and the "Command names and the registry" paragraph.

**Not in this plan.** `fin mcp` (deferred, 7G OD8). Aliases for plugin commands (`plugin:@pub/name/cmd`: a manifest matter; a follow-up issue is filed in Task 2). Flag and argument renames: the input schema's own additive rule covers them (a renamed flag keeps the old one as a hidden clap alias); no ledger.

## Global constraints

- `AGENTS.md`. No new dependency. `crates/fin/src/registry.rs` is at 554 lines of 600: Task 1 moves before it adds (see its Files).
- The `fin` map stays under 1,500 tokens (1,014 today): aliases never appear in the map or in `fin help`.
- Output on success stays one JSON document and nothing on stderr (`crates/fin/tests/support/mod.rs:316-331`).
- The runtime never reads the clock to decide whether an alias works: an alias is `live` or `retired` in the row, and changing that is a code change.
- Policy only tightens through an old name: a `deny` or `ask` written for a name holds for ever; an `allow` through a retired name does not.
- Prefix shell commands with `rtk`. One `CARGO_TARGET_DIR` per worktree; `df -h` before a full build.

## What exists (read 2026-11-23)

- The registry: `Command {name, group, args, summary, write, mutates, composable, schema}` (`crates/fin/src/registry.rs:11-32`), rows in `registry.rs` (`COMMANDS`), `registry_edit.rs`, `registry_settings.rs`, `registry_inspect.rs`, `registry_plugins.rs`, `registry_library.rs`, `registry_agent.rs`, chained by `commands()` (`registry.rs:521-533`). A command is known by `name` alone; `schema` is the input only.
- One command is also listed, by name, in: the RPC rows (`registry_rpcs.rs`, `registry_rpcs_edit.rs`), path arguments (`agent_paths.rs` `PATH_ARGS`), `flag_guard.rs`, fin-core's journal table `CLI_COMMANDS` (`crates/fin-core/src/events/names.rs`; checked by `crates/fin/src/diag/tests.rs:143`), and the flags test (`registry_agent_tests.rs`).
- Exports: `fin schema --registry` → `packages/contracts/registry.json` (165 commands and the plugin-command pattern row, `version: 1`; `commands/schema_registry.rs:36-79`), decoded by `packages/contracts/src/registry.ts` and drift-gated by `scripts/check-registry.mjs`; `fin schema commands` (`commands/schema.rs:92`), read per binary by the server's `FinIndex` (`apps/finisherd/src/agent/builtin/fin-tool.ts:65-105`).
- Outputs are hand-built `json!` documents printed by `output::ok` (`crates/fin/src/output.rs:103`); nothing declares or checks them.
- Where command names are persisted, and how each is matched today:
  - **Rules** (`finisher.rules.json`, local rules, role rules): `Rule.command` is a glob (`packages/contracts/src/rules.ts:26-31`), matched with `globMatch` against **every** name `commandsOf` returns (`apps/finisherd/src/agent/rules.ts:134`, `command-of.ts:216`); the strictest verdict wins.
  - **Remembered approvals**: an exact name in the rules file and in `agent_remembered.command` (`remember.ts:137-189`, `rule-store.ts:85-89`); lifted only when `rule.command` equals the request's name (`rules.ts:168,237`).
  - **Role files** (`apps/finisherd/src/agent/roles/*.json`): `rules[].command` as above; `tools.allow` holds tool names, not commands (`roles.ts:18-20,125`).
  - **Hook `match`**: a glob over the same names (`packages/contracts/src/hooks.ts:76-109`, `apps/finisherd/src/hooks/engine.ts:362-363`, names from `hooks/chain.ts:91-95`).
  - **Skills** (`apps/finisherd/src/agent/skills/*.md`, 20 files): every `fin …` in them is parsed by `fin`'s own clap definition in `crates/fin/src/guide_topics_tests.rs`.
  - **`batch` lines and `apply` specs** (`{cmd, args}`; `commands/lines.rs`, `apply_spec.rs`), often files an agent keeps.
  - **The journal** (`cli.command`'s command name, `agent.toolCall.command`): `CLI_COMMANDS`, anything else `other` (`crates/fin/src/diag.rs:330`).
  - **Attribution**: the `fin-args-hash` header hashes `{args, cmd, flags}` with the command's name (`diag.rs:234-243`); the server derives the same hash from a shell line (`agent/cli/attribution.ts`).
- "Alias" already means something else in fin-core: `clip.trim` and `clip.delete` **ops** are wire aliases of `item.*` ops (`registry_rpcs_edit.rs:5-35`). This plan says **command alias** throughout and does not touch op aliases.
- A precedent for a history gate: `scripts/check-sdk-surface.mjs` (a recorded file whose landed entries are never rewritten, checked against the merge base, `FIN_GATE_BASE`).

---

# Batch F1: identity (Tasks 1–2)

## Task 1: ids, command aliases, the ledger and the rename gate (#325)

**Problem.** Renaming a command silently breaks every persisted reference to it, and nothing notices (`registry.rs:548`: `find` by name).

**Files.** `crates/fin/src/registry.rs` (the struct, `resolve`; first move the `project`, `read`, `branch`, `history`, `review` and `try` rows out to new `registry_core.rs` to make room, a move-only commit), the other `registry_*.rs` row files (the two new fields on every row, mechanical), new `crates/fin/src/registry_alias.rs` (`Alias`, `Resolved`, the argv rewrite) + `registry_alias_tests.rs`, `crates/fin/src/main.rs` (rewrite before clap; `deprecated` on the document), `commands/lines.rs` (`cmd` of a batch line and an apply edit), `commands/schema.rs` (`fin schema <alias>`; `id`, `aliases` in `fin schema commands`), `commands/schema_registry.rs` (the export), `output.rs` (`ok` adds `deprecated`), `diag.rs` (`describe` and the journal name use the id), `crates/fin-core/src/events/names.rs` (`CLI_COMMANDS` holds ids; see Collisions for its generated mirror), `packages/contracts/registry.json` (regenerated), new `packages/contracts/registry-ledger.txt`, `packages/contracts/src/registry.ts` (schema), `scripts/check-registry.mjs` + `check-registry.test.mjs`, `crates/fin/tests/cli_schema_registry.rs`, new `crates/fin/tests/cli_alias.rs`. One new error code, `COMMAND_RETIRED` (usage, exit 2): a row in `crates/fin-errors/src/codes/cli.rs` if D51 Task 2 has merged, else in `output_codes.rs` and `console/exit-codes.ts`.

**Open design points** (recommendation first):

1. **The id.** (a) *Recommended:* the id is the command's **first shipped name, frozen**: `clip.insert` keeps the id `clip.insert` whatever it is called later. Readable in a journal and a ledger, no second namespace, and equal to the name for every command until its first rename. A row states `id` only when it differs from `name`. (b) Opaque ids (`c0042`): nothing readable anywhere, and every row needs one today. (c) No id, only name plus aliases: nothing stable to store in the journal or a neutral tool call across two renames.
   - Decided (design review, 2026-11-23): (a). A name that was ever an id, a name or an alias is never given to another command (the ledger, point 4).
2. **The alias row.** `Alias {name, since: "YYYY-MM-DD", until: "YYYY-MM-DD", state: Live | Retired}`. `live`: `fin <alias> …` runs the command and the document carries `deprecated: {command, use, until}`. `retired`: `fin <alias> …` answers `COMMAND_RETIRED {command, use}` (exit 2) with the fix `fin <new words> …`. A retired alias stays in the row for ever: it keeps the name reserved and keeps old `deny`/`ask` rules and hooks matching (Task 2).
   - Decided (design review, 2026-11-23): as stated. The window's length and unit are Owner question 1; the gate checks `until − since ≥ WINDOW` once that is fixed. Dates are checked against today only by `node scripts/check-registry.mjs --today` (lists live aliases past `until`, refuses a retired alias whose `until` is still ahead), run with `rtk pnpm check:dep-age` before a release, never by `pnpm gates` (which must give the same answer for a commit on any day).
3. **Resolution in `fin`.** *Recommended:* one function, `registry::resolve(name) -> Current(&Command) | Alias(&Command, &Alias) | Retired(&Command, &Alias) | Unknown`, used by (i) the command line: `main.rs` rewrites the leading words of argv to the current words **before clap** (a rename may cross groups, `clip.insert` → `item.insert`, which a clap alias cannot express); (ii) `batch` and `apply` lines (`lines.rs`); (iii) `fin schema <cmd>` and `fin help`. Everything after the rewrite sees the current name: the `fin-args-hash` (`diag.rs:243`), the idempotency args hash, path-argument rules, the RPC rows. The journal's `cli.command` name is the **id**.
   - Decided (design review, 2026-11-23): as recommended. `deprecated` is a top-level key of the success document (stdout stays one document, stderr empty); every output schema admits it (Task 3).
4. **The ledger and the gate.** *Recommended:* `packages/contracts/registry-ledger.txt`, one line per name a command has ever had: `<id>\t<name>`, plus `<id>\t!removed` for a command taken out. Lines are only ever added, and `--write` rewrites the file sorted and without duplicates, so it meets the registries plan's conditions for `merge=union` (one entry per line, repaired by a generator, compared by a gate) and two streams adding commands never conflict. `scripts/check-registry.mjs` gains, beside the drift check: `COMMAND_RENAMED_WITHOUT_ALIAS` (a ledger name that is neither its id's current name nor one of its aliases), `COMMAND_NAME_REUSED` (a name under two ids), `COMMAND_NOT_IN_LEDGER` (`--write` appends it), `COMMAND_REMOVED_UNRECORDED` (an id gone with no `!removed` line), `ALIAS_REVIVED` (a retired alias live again), `REGISTRY_LEDGER_EDITED` (a line of the merge base missing or changed; the range is `check-sdk-surface.mjs`'s, `FIN_GATE_BASE`).
   - Decided (design review, 2026-11-23): as recommended. Removing a command is a breaking step (D39): the `!removed` line must cite an issue in the commit.
5. **The export.** `registry.json` rows gain `id` (always) and `aliases` (when any); `fin schema commands` rows gain the same, so the server's `FinIndex` resolves an alias argv exactly as `fin` does. Additive keys: `version` stays 1 (D39; the server and `fin` ship together).
6. **Testing without a real rename.** No command needs renaming today. *Recommended:* the resolver, the rewrite and the export take the row list as a parameter and are unit-tested over synthetic rows; one fixture command with a live and a retired alias exists only under `fin`'s `test-hooks` feature (`crates/fin/Cargo.toml:20-24`; release builds never have it, `scripts/check-test-hooks.mjs`) for `cli_alias.rs`.
   - Decided (design review, 2026-11-23): as recommended.

**Steps.**
- [ ] **1.1 Move** the core rows to `registry_core.rs`; all tests green before and after. Commit `refactor(fin): move the core command rows out of registry.rs`.
- [ ] **1.2 Failing tests (Rust).** `registry_alias_tests.rs`: `resolve` over synthetic rows (current, live, retired, unknown); the argv rewrite across groups and with global flags before the words; `ids_default_to_names`; `no_name_twice` (names, ids and aliases of the real registry are pairwise distinct); `aliases_never_in_the_map`. `cli_alias.rs`: the fixture's live alias runs and the document has `deprecated`; its retired alias exits 2 with `COMMAND_RETIRED` and the fix; a batch line and an apply edit naming the live alias commit; `fin schema <alias>`; the `fin-args-hash` of an alias run equals the current name's. `cli_schema_registry.rs`: every row has an `id`. `diag/tests.rs`: `CLI_COMMANDS` is checked against ids. Run: fail (no field, no module).
- [ ] **1.3 Failing tests (gate, `check-registry.test.mjs`).** Each code of point 4 on a fixture tree; `--write` appends new commands and never rewrites a line.
- [ ] **1.4 Implement**; `node scripts/check-registry.mjs --write` (the ledger's first content: 165 lines, id = name; the `plugin:<id>/<command>` pattern row has no ledger line).
- [ ] **1.5 Spec.** "Design (2026-11-23, #325): …" in agent §11.2 (id format, alias states, resolution in `fin`, the ledger and gate codes), §7.2, arch §9 item 12, arch §4 rule 6.
- [ ] **1.6 Verify.** `rtk cargo test -p fin registry`, `rtk cargo test -p fin --test cli_alias --test cli_schema_registry --test cli_batch --test cli_apply --test cli_guide`, `rtk cargo clippy -p fin --all-targets -- -D warnings`, `rtk pnpm --filter @finisher/contracts test`, `rtk pnpm test:gates`, `rtk pnpm gates`. Commit `feat(fin): stable command ids, aliases with a window, and a gate on renames (#325)`.

## Task 2: persisted references resolve through aliases (#325)

**Problem.** After a rename, a `deny` rule on the old name stops matching (`rules.ts:134` matches the names `commandsOf` returns, which hold only the new one), a remembered approval stops lifting, and a hook stops firing, all silently.

**Files.** `packages/contracts/src/registry.ts` (`resolveCommand`, `namesOf`, `idOf`) + new `registry.test.ts`; `apps/finisherd/src/agent/command-of.ts` (`commandsOf`, `commandOfArgv`); `agent/rules.ts` (the two exact comparisons, the name shown on a card and in `RULE_DENIED`); `agent/rules-rpc.ts` and `console-rules.ts` (`renamed` on a listed rule); `agent/builtin/fin-tool.ts` (`FinIndex` resolves alias words); `agent/cli/attribution.ts` (hash with the current name); `agent/journal.ts` (`commandOfArgv` → id); `crates/fin/src/guide_topics_tests.rs`; tests `agent-command-of.test.ts`, `agent-rules.test.ts`, `agent-remember-lift.test.ts`, `agent-roles.test.ts`, `hooks-engine.test.ts`, `agent-attribution.test.ts`.

**Open design points.**
1. **Rules (`deny`, `ask`).** (a) *Recommended:* `commandsOf` returns, for every command it names, the current name and then **every alias of it, live and retired**, before the closing `rpc:<method>`. Rule matching is unchanged (globs over the list, strictest wins), so `deny clip.insert` and `deny clip.*` keep holding after `clip.insert` becomes `item.insert`, for ever. This is the module's own contract: "an extra name can only tighten, never loosen" (`command-of.ts:7-11`). (b) Rewrite rule files at load: the person's file changes under them, and a glob cannot be rewritten. (c) Match only live aliases: a `deny` lapses the day the alias retires.
   - Decided (design review, 2026-11-23): (a). The name shown on an approval card and in `RULE_DENIED.details.command` is always the current one; `details.matchedAs` names the alias when the rule matched through one.
2. **Remembered approvals and exact `allow`.** (a) *Recommended:* the two exact comparisons (`rules.ts:168`, `rules.ts:237`) compare **ids**: a remembered `allow` written for a name that is now a **live** alias still lifts; one written for a **retired** alias does not (the person is asked again, and the card says the remembered rule names a retired command). `agent_remembered` rows and the rules file are not rewritten (`rule-store.ts:88` keeps comparing the file's string with the stored string, both old). (b) Lift through retired aliases too: an approval given for one command would outlive two renames of meaning.
   - Decided (design review, 2026-11-23): (a): loosening ends with the window, tightening never does.
3. **Hooks.** A hook's `match` is tested against the same list (`engine.ts:363`), so a hook written for an old name keeps running, live or retired: a hook observes or blocks, it never loosens. The event's payload keeps naming the current command.
   - Decided (design review, 2026-11-23): as stated; no change in `hooks/engine.ts`, one test.
4. **Reporting.** `agent.rules.list` and `finisherd agent rules ls` add, per rule: `renamed: {to, state, until}` when its `command` is exactly an alias, and `oldNamesOnly: true` when a glob matches aliases but no current name. Nothing fails at load: refusing a rules file because a name retired would drop its other rules.
   - Decided (design review, 2026-11-23): as stated. Hook listings get the same two fields if a hook listing exists by then (check `hooks/rpc.ts`).
5. **Bundled content must use current names.** `agent-roles.test.ts`: every non-glob `rules[].command` of `agent/roles/*.json` that is not `tool:` or `rpc:` is a current registry name (`workspace.gc`, which 7G Task 11 adds, is the one allowed exception until that task lands; the test names it and fails when it stops being needed). `guide_topics_tests.rs`: an example that parses only through an alias fails. Role, rule and skill content from plugin packs resolves through the same functions when those kinds are consumed (not yet: 7G OD9).
6. **Eval oracles** (agent §14). Check in step 2.1 whether `packages/eval` task files name commands; if they do, they resolve through `resolveCommand` at load and a retired name fails the task's load with the new name in the message. Not verified here.
7. **Plugin commands.** Their names come from the host's record (`PLUGIN_COMMAND_NAME`); a plugin that renames a command breaks rules naming it. Out of scope: file an issue "command aliases in plugin manifests (D54 for `plugin:` names)" and link it from #325 and the `arch-186-plugin-command-identity` thread.

**Steps.**
- [ ] **2.1 Read** `packages/eval` for command names in task files and `hooks/rpc.ts` for a listing; record both findings here (plan edit, same commit).
- [ ] **2.2 Failing tests** over a registry fixture with a live and a retired alias (`REGISTRY` is decoded from JSON at module load: the functions take the registry as an argument, defaulting to it): `resolveCommand`/`namesOf`/`idOf`; `commandsOf` lists aliases after the current name and before `rpc:`; `deny` on a retired alias still denies, the card names the current command, `matchedAs` set; a remembered `allow` on a live alias lifts, on a retired one does not; a hook `match` on a retired alias runs; `rules ls` shows `renamed` and `oldNamesOnly`; `FinIndex.parse` of an alias argv names the current command, and the attribution hash of a shell line using the alias equals `fin`'s; the bundled-roles test; the skills test. Run: fail.
- [ ] **2.3 Implement.** File the plugin-alias issue.
- [ ] **2.4 Spec.** "Design (2026-11-23, #325)" in agent §7.2 (rules, cards), §7.3 (remembered approvals), §6.2 (roles), §9.3 (hooks), §11.2 (skills, lines), §12.3 (attribution); plugins-first-class "Command names and the registry".
- [ ] **2.5 Verify.** `rtk pnpm --filter @finisher/contracts test`, `rtk pnpm --filter finisherd test agent-command-of agent-rules agent-remember-lift agent-roles hooks-engine agent-attribution`, `rtk cargo test -p fin guide_topics`, typecheck, `rtk pnpm gates`. Commit `feat(agent): rules, remembered approvals, hooks and roles resolve command names through aliases (#325)`.
- [ ] **Batch F1 review (Codex):** no path loosens through a retired alias; no path stops tightening after a rename; `fin` and the server resolve an alias identically (same hash); the gate cannot be satisfied by editing a landed ledger line.

---

# Batch F2: outputs (Tasks 3–4)

## Task 3: declared output schemas, checked in tests (#325)

**Problem.** `fin schema <cmd>` declares the input only; a field dropped from an answer is found by whichever agent or test read it.

**Files.** `crates/fin/src/registry.rs` (`Output`, the field on `Command`), every row file (the field, `Output::UNTYPED` where not yet typed; done in the same mechanical pass as Task 1's fields if both tasks are in flight together), new `crates/fin/src/registry_output.rs` (`output_of::<T>()`, `lines_of::<T>()`, the check) + tests, `output.rs` (`ok`, `stream_line`: the check under `test-hooks`), `commands/schema.rs` (`fin schema <cmd> --output`, `fin schema --outputs`), new `packages/contracts/fin-outputs.json` (generated), `scripts/check-registry.mjs` (drift of the second file; the additive rule) + test, new `scripts/fin-output-breaks.json` (the allowed breaks, empty), `crates/fin/tests/support/mod.rs` (`fin_cmd` sets the switch), new `crates/fin/tests/data/untyped-outputs.txt`, new `crates/fin/tests/cli_output_schema.rs`.

**Open design points.**
1. **What a row declares.** *Recommended:* `Output {schema: fn() -> Value, check: fn(&Value) -> Result<(), String>}` built from one Rust type per command by `output_of::<T>()`: `schema` is `schemars`' (as the input's `schema_of`), `check` deserialises the document into `T` with unknown fields refused. One type gives both, so the schema cannot describe something the check does not check, and no JSON Schema validator is needed (the tree has none for `$ref`/`oneOf`). A command with several shapes (`--dry-run`, `--no-wait`) declares an untagged enum; a streamed answer (`output::streaming`, JSONL) declares its line type with `lines_of::<T>()`.
   - Decided (design review, 2026-11-23): as recommended. Commands are free to keep building `json!` until their typed pass (Task 4); the check is what binds them.
2. **Where the check runs.** `fin` has no library target (`crates/fin/Cargo.toml:9-17`), so integration tests cannot call the registry. *Recommended:* under the `test-hooks` feature, with `FIN_TEST_CHECK_OUTPUT=1` (set by `fin_cmd`, `tests/support/mod.rs:289`), `output::ok` and `stream_line` run the running command's `check` and, on a mismatch, exit 6 with `INTERNAL {command, at, reason}` instead of printing. Every existing `cli_*.rs` test then checks the output of every command it runs, with no test edited. Release builds do not contain the switch.
   - Decided (design review, 2026-11-23): as recommended.
3. **The envelope.** Every success document may carry `deprecated` (Task 1); the check removes it before deserialising. Nothing else is common to all commands.
4. **The export and the additive rule (D39).** *Recommended:* `fin schema --outputs` → `packages/contracts/fin-outputs.json` (`{version: 1, outputs: {<id>: <schema>}}`, sorted), drift-gated with `registry.json`. Against the merge base the gate refuses a **breaking** change of a landed schema: a property removed, a type changed, an enum member removed, a required property made optional or absent (`OUTPUT_SCHEMA_BREAKING`), unless `scripts/fin-output-breaks.json` lists `{id, path, issue}` for it (the shape of `scripts/dep-age-allow.json`). Adding a property, a definition or an enum member passes.
   - Decided (design review, 2026-11-23): as recommended; a break needs an issue, as a class change does in the error catalogue.
5. **The ratchet.** `tests/data/untyped-outputs.txt` lists the ids with `Output::UNTYPED`; `untyped_only_where_listed` fails for a command that is untyped and not listed, and for a listed one that is typed. The list only shrinks; a new command must declare its output.
6. **Errors.** A failure document is the error catalogue's (D51): `finish()` checks it there (`2026-11-23-arch-errors.md` Task 3). This task checks success documents only.

**Steps.**
- [ ] **3.1 Failing tests.** `registry_output` unit tests: `check` takes a value of its type, refuses an unknown key, strips `deprecated`; `lines_of`. `cli_output_schema.rs`: `fin schema status --output` is a schema; with the switch on, a fixture command (under `test-hooks`) that prints a key its type lacks exits 6 naming the key; `untyped_only_where_listed`. Gate test: drift of `fin-outputs.json`; each breaking kind is `OUTPUT_SCHEMA_BREAKING`; an added property passes; a listed break passes. Run: fail.
- [ ] **3.2 Implement** with `status`, `context` and `budget` typed as the worked examples (three shapes: a read, a session view, one with optional parts); every other id goes into `untyped-outputs.txt`.
- [ ] **3.3 Spec.** "Design (2026-11-23, #325)" in agent §11.2 and arch §9 item 12 (the declaration, the check, the export, what counts as breaking).
- [ ] **3.4 Verify.** `rtk cargo test -p fin` (the whole crate: the switch is on for every CLI test), clippy, `rtk pnpm test:gates`, `rtk pnpm gates`. Commit `feat(fin): declared output schemas, checked on every test run, with an additive-only gate (#325)`.

## Tasks 4a–4d: typed outputs per group (#325)

One branch per set of groups (as `registry.json`'s `group`), in parallel; each owns its command modules and its lines of `untyped-outputs.txt`: **4a** `project`, `read`, `branch`, `history`, `review`, `try`, `meta`; **4b** the edit groups (`asset` … `style`, `batch`: writes return deltas, so expect one shared result type with per-command `resolved` parts); **4c** `media`, `cache`, `fonts`, `job`, `library`, `diagnostics`, `eval`; **4d** `plugin`, `registry`, `approval`, `agent`, `session`. The `plugin-command` pattern row stays untyped by nature (a plugin command's result is the plugin's): it is the one permanent line of `untyped-outputs.txt`, with that reason beside it.

**Steps (each).**
- [ ] **4x.1 Failing test:** delete the group's lines from `untyped-outputs.txt`: `untyped_only_where_listed` fails for each.
- [ ] **4x.2 Implement** the types from what the commands print today (the CLI tests, with the switch on, are the proof: a field a test produces and the type lacks fails). No output changes; a real inconsistency found (two shapes for one meaning) is listed in the PR for a later, deliberate change.
- [ ] **4x.3 Verify.** `rtk cargo test -p fin`, `node scripts/check-registry.mjs` (the export regenerated), `rtk pnpm gates`. Commit `feat(fin): typed outputs for the <groups> commands (#325)`.
- [ ] **Batch F2 review (Codex):** five commands per group run by hand against `fin schema <cmd> --output`; the switch is unreachable in a release build (`scripts/check-test-hooks.mjs`); `untyped-outputs.txt` holds only the `plugin-command` row, or its rest is listed in #325.

---

# Batch F3: names for tools, and the layout (Tasks 5–6)

## Task 5: registry names in the MCP and model tool-name grammars (#325)

**Problem.** A registry name (`clip.insert`, `plugin:@pub/name/cmd`) is not a legal tool name for a model API or an MCP client; today nobody maps them because the built-in loop has one `fin` tool (`builtin/tools.ts:13-17`) and `fin mcp` is deferred. The mapping is part of the contract, so it is fixed and tested now and consumed later.

**Files.** New `packages/contracts/src/tool-names.ts` + test; `crates/fin/src/commands/schema_registry.rs` (`toolName` per row); `packages/contracts/registry.json` (regenerated), `registry.ts` (schema); `crates/fin/src/registry_alias_tests.rs` or a new `registry_names_tests.rs` (the grammar of registry names).

**Open design points.**
1. **The target grammar.** *Recommended:* the intersection of what the model APIs and MCP clients take: `^[A-Za-z0-9_-]{1,64}$`, with 48 characters as our own limit so that Claude Code's `mcp__finisher__` prefix (15 characters, `agent/claude/mcp-host.ts:57`) still fits in 64. Step 5.1 checks the three grammars against the providers' current documents and the MCP specification (not verified here).
2. **Built-in commands.** `toolName` = the **id** with `.` → `_` (`clip_insert`, `cherry-pick` unchanged). From the id, not the name, so a tool name never changes on a rename. Injective because no registry name holds `_`: a test pins the name grammar (`^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)?$`; all 165 static names fit today, the longest is 21 characters).
3. **Plugin commands.** `plugin:@pub/name/cmd` → `x_<pub>_<name>_<cmd>` when that fits 48 characters, else `x_<first 26 characters of pub_name_cmd>_<16 hex of BLAKE3 of the full name>`. `x_` cannot meet a built-in (no group is named `x`; the test forbids one). The reverse is **by table, never by parsing**: whoever offers tools builds `toolName → registry name` for the commands it offers and refuses a collision at build time (`TOOL_NAME_COLLISION`, with both names).
4. **MCP groups.** Agent §4.3 gives `fin mcp` one tool per command **group**: group names must fit the same grammar (they do: 37 groups, lower-case words and `plugin-command`); the test pins it.
   - Decided (design review, 2026-11-23): points 1–4 as stated. No consumer is built: the built-in loop keeps its one `fin` tool, and `fin mcp` stays deferred (7G OD8).

**Steps.**
- [ ] **5.1 Check** the grammars (model APIs, MCP, Claude Code's prefix); record the sources and the date in agent §4.3.
- [ ] **5.2 Failing tests.** `tool-names.test.ts`: the three forms; the 48-character boundary; two long plugin names sharing 26 characters differ; the table refuses a collision; every `registry.json` row's `toolName` matches the grammar and all are distinct. Rust: the name and group grammars.
- [ ] **5.3 Implement**; regenerate `registry.json`.
- [ ] **5.4 Spec.** "Design (2026-11-23, #325)" in agent §4.3 and plugins-first-class "Command names and the registry".
- [ ] **5.5 Verify.** `rtk pnpm --filter @finisher/contracts test`, `rtk cargo test -p fin registry`, `rtk pnpm gates`. Commit `feat(contracts): registry names map to tool names, pinned by a gate (#325)`.

## Task 6: one module per feature holds a command's whole row (#325, #230)

**Problem.** A new command edits the row file, the RPC rows (`registry_rpcs*.rs`), `PATH_ARGS` (`agent_paths.rs`), `flag_guard.rs`, `CLI_COMMANDS` in fin-core and the flags test: six shared files, so two streams adding commands conflict with no name clash (#230).

**Depends on:** Tasks 1 and 3 (the row's final fields), 7G Tasks 11–14 (they add rows to `registry_agent.rs`), and Task 2 of `2026-11-23-arch-registries.md` (the generator and gate).

**Design.** The module shape is the registries plan's (its "feature module" rules and its table row for D54): `crates/fin/src/registry/<group>.rs`, each exporting `ORDER` (the registry's order is observable: the server names the first matching command in registry order), `COMMANDS` and `ROWS`; the generated index is `crates/fin/src/registry/index_gen.rs`. *Recommended on top of it:* a module also holds its commands' path arguments (today `agent_paths.rs` `PATH_ARGS`) and their dry-run and idempotency exceptions (today the lists of `flag_guard.rs`), so a command is one module. `CLI_COMMANDS` becomes the generated mirror that plan names (`crates/fin-core/src/events/names_cli_gen.rs`, from `registry.json`, holding **ids**), by one emitter this plan adds (`scripts/registries/fin-commands.mjs`); `CLI_FLAGS` likewise.
- Decided (design review, 2026-11-23): as recommended, move-only: `registry.json`, `fin-outputs.json`, the ledger and `fin`'s map are byte-identical before and after, which is the test.

**Steps.**
- [ ] **6.1 Pin:** copy the four generated outputs (`registry.json`, `fin-outputs.json`, the map, `fin schema commands`) to a temp dir.
- [ ] **6.2 Move** one feature per commit; after each, the four outputs are unchanged and `rtk cargo test -p fin registry` passes.
- [ ] **6.3 Verify.** `rtk cargo test -p fin`, clippy, `rtk pnpm gates`. Commits `refactor(fin): the <feature> commands register in one module (#230)`.
- [ ] **Batch F3 review (Codex):** the outputs are identical; adding a sample command touches one feature file plus generated files and the ledger.

---

## File ownership

| Task | Owns (creates or edits) |
|---|---|
| 1 | `crates/fin/src/registry.rs`, `registry_core.rs` (new), `registry_alias.rs` (new, + tests), every `registry_*.rs` row file (two fields), `main.rs`, `commands/{lines,schema,schema_registry}.rs`, `output.rs` (`deprecated`), `diag.rs`, `packages/contracts/registry.json`, `registry-ledger.txt` (new), `src/registry.ts` (schema), `scripts/check-registry.mjs` (+ test), `crates/fin/tests/cli_alias.rs` (new) |
| 2 | `packages/contracts/src/registry.ts` (functions), `apps/finisherd/src/agent/{command-of,rules,rules-rpc,console-rules,journal}.ts`, `agent/builtin/fin-tool.ts`, `agent/cli/attribution.ts`, `crates/fin/src/guide_topics_tests.rs`, the six test files |
| 3 | `crates/fin/src/registry_output.rs` (new), `registry.rs` (`Output`), row files (one field), `output.rs` (the check), `commands/schema.rs`, `packages/contracts/fin-outputs.json` (new), `scripts/check-registry.mjs` (second file, additive rule), `scripts/fin-output-breaks.json` (new), `crates/fin/tests/support/mod.rs` (`fin_cmd`), `tests/data/untyped-outputs.txt`, `tests/cli_output_schema.rs` |
| 4a–4d | the command modules of their groups under `crates/fin/src/commands/`, their rows' `output`, their lines of `untyped-outputs.txt` |
| 5 | `packages/contracts/src/tool-names.ts` (new, + test), `commands/schema_registry.rs` (`toolName`), `registry.json`, `registry.ts` (schema) |
| 6 | `crates/fin/src/registry/**` (new), the old `registry_*.rs`, `registry_rpcs*.rs`, `agent_paths.rs`, `flag_guard.rs` (their tables move), `scripts/registries/fin-commands.mjs` (new), `crates/fin-core/src/events/names_cli_gen.rs` (generated), `names.rs` (the hand tables go) |

Tasks 1, 3 and 5 all edit `registry.rs`, the row files, `schema_registry.rs`, `registry.json` and `check-registry.mjs`: they run **in that order, never in parallel**. Task 2 runs beside Task 3.

## Dependencies

- **Can start now:** Task 1 (it collides only mechanically with 7G Tasks 11 and 13, which add rows; whoever merges second adds the fields to the new rows, and `no_name_twice` and the ledger gate tell them). Task 5 after Task 1 (it needs ids).
- Task 2 after Task 1. Task 3 after Task 1. Tasks 4a–4d after Task 3, in parallel. Task 6 last: after 7G Tasks 11–14 and the registries plan's Task 2.
- **7G:** its Task 15 (e2e `workspace`) gains one step (a batch line through the fixture alias is not possible in a release binary: instead assert `fin schema --registry` rows carry `id`); its Task 16 (spec as built) records D54 as built from this plan. 7G's Tasks 11–14 do not wait for this plan.
- **D51 plan** (`2026-11-23-arch-errors.md`): `COMMAND_RETIRED` is declared there once its Task 2 has merged; its Task 5 (neutral tool calls) calls Task 2's `resolveCommand` for old names. Neither blocks the other.
- **D41 (`-arch-seen-rev.md`)** adds the rev to every read's answer: if it lands after Task 4, it adds the field to the typed outputs (an additive change the gate passes); if before, Task 4 types it.
- Not needed: schema 9 (U2 stage 1), 6F, 8C.

## Collisions

- **`2026-11-23-arch-registries.md` (XCUT-8, #230).** It leaves `registry*.rs`, `registry_rpcs*.rs`, `schema_registry.rs`, `main.rs` (`Cmd`), `registry.json`, `contracts/src/registry.ts`, `CLI_COMMANDS`/`CLI_FLAGS` and `command-of.ts` (`RPC_ONLY`) to D54, fixes the module shape (`ORDER`, `COMMANDS`, `ROWS`) and regenerates `registry.json` in merges (its Task 1). Expected of it: (1) its Task 2 (generator, `scripts/check-registries.mjs`) before this plan's Task 6; this plan adds one emitter and one line to its emitter list; (2) `scripts/regen.mjs` also runs `node scripts/check-registry.mjs --write` (the ledger and `fin-outputs.json` with `registry.json`); (3) `.gitattributes`: `merge=union` for `packages/contracts/registry-ledger.txt` and the generated `names_cli_gen.rs`; `registry.json` and `fin-outputs.json` are JSON and are resolved by regeneration; (4) if D54 has not started when its Batch C opens it leaves the registry as it is, so Task 6 is this plan's to do, once. It refers to this plan as `2026-11-23-arch-errors.md` and `2026-11-23-arch-fin-commands.md`: the plan was split into `2026-11-23-arch-errors.md` and this file.
- **`2026-11-23-arch-errors.md`.** Shared files: `crates/fin/src/output.rs` (its Task 2 rewrites `exit_code`, this plan's Tasks 1 and 3 touch `ok`/`stream_line`: different functions), `crates/fin/tests/support/mod.rs` (its Task 3 edits `finish`, this plan's Task 3 edits `fin_cmd`), `apps/finisherd/src/agent/journal.ts` (its Task 6 and this plan's Task 2: the `command` line; second to merge adapts), `console/exit-codes.ts` (only if `COMMAND_RETIRED` lands before its Task 2).
- **`-arch-seen-rev.md` (D41):** `crates/fin/src/commands/*` (every write sends `seenRev`, every read returns a rev) meets Tasks 4a–4d file by file: D41 changes behaviour, Task 4 only adds types; sequence per group, D41 first where both are ready. **`-arch-subject.md` (D53):** `agent/rules.ts` and `command-of.ts` if it moves kind checks behind predicates there (Task 2 touches the comparisons at `rules.ts:168,237` and the names list only). **`-arch-client-additions.md` (D50):** `project.list` gets a `fin` row "once 7G gives it one" (`command-of.ts:57-58`): a new row, in whichever order. **`-arch-client-gates.md`, `-arch-vocabularies.md`, `-arch-store-seam.md`, `-arch-job-inputs.md`:** no shared file expected; any `fin` command they add is a row plus a ledger line.
- **Running streams.** 7G (`sp7g-*`): `registry_agent.rs`, `registry_agent_tests.rs`, `registry.json`, the role files (`workspace.gc`), as above. P4 plugins (`arch-186-plugin-command-identity`: the `identity` of plugin command rows in `schema_registry.rs`/`registry_rpcs_edit.rs`; it and Task 1 both regenerate `registry.json`: land it first, it is smaller). AG1 (agent safety) is likely in `agent/rules.ts`, `permissions.ts`, `reach.ts`: Task 2's edit to `rules.ts` is two comparisons and one display name; agree the order with that stream. 7E-2 (`sp7e2-*`) and 7H (`sp7h-*`) read `fin schema commands` (`FinIndex`, the eval runner): additive keys only. `win-followups`, `mac-hook-ready`, `p3-*`, `plug-451-artifact-schema`, `arch-313-artifact-kinds`, `arch-d40-schema9`, `sp6b2-*`, `svg-fonts`: no file of this plan in their diffs against the integration branch (checked 2026-11-23); any of them that adds a command later meets the ledger gate, which tells it what to run.

## Spec corrections

1. Agent spec §7.2 (the D54 note), §9.3 (the D54 amendment) and §11.2 (the D54 paragraph), and plugins-first-class "Command names and the registry" and its 7G row: "Design: … in the 7G plan" → "in `docs/superpowers/plans/2026-11-23-arch-fin-commands.md` (7G Batch F)". The 7G plan (revision 2) has no D54 task.
2. Agent spec §11.2's D54 paragraph lists the persisted references as "rules files and remembered approvals, role files, hook `match` patterns, skills, eval oracles": add **`batch` lines and `apply` specs**, **the journal's command names** (`CLI_COMMANDS`) and **the `fin-args-hash` of attribution** (§12.3), which also hold command names (`commands/lines.rs`, `crates/fin/src/diag.rs:234-243,330`).
3. Agent spec §6.2 / `roles.ts:18-20`: a role's `tools.allow` holds tool names (`fin`, `workspace_*`, the Claude Code vocabulary), not `fin` command names; plugins-first-class "Command names and the registry" lists "a role's `tools.allow`" among the places that hold command names: strike it there, or say "a role's rules".
4. Arch §9 item 12 says "MCP tools and plugin command groups are generated into help, schema and MCP" while agent §4.3 defers `fin mcp` (7G OD8): add "(MCP deferred, agent §4.3)" to item 12.
5. `crates/fin/src/registry.rs:1-2` (module doc, not a spec): "names, groups, usage lines, summaries and input schemas" gains ids, aliases and output schemas when Tasks 1 and 3 land.

## Owner questions

1. **The deprecation window of a command alias.**
   1. 12 months from the release that renames, and never fewer than two minor releases (the promise D45 makes for the plugin host API).
   2. 6 months, at least one minor release.
   3. Releases only (two minor releases), no dates.
   - **Recommendation: 1**: rules files, hooks and skills are edited rarely, and one promise across `fin` and the plugin API is easier to state than two.
2. **When the contract starts to bind.** No release has shipped; no user file names a command yet.
   1. The gate is on from Task 1 (a rename needs an alias and a ledger line), but until the first public release an alias may be retired at once.
   2. The full window applies from Task 1.
   3. No gate until the first public release.
   - **Recommendation: 1**: the mechanism is exercised from now and bundled content stays honest, without carrying aliases nobody outside the repository could depend on.

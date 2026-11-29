// The pack the host's own agent content moves to (plugins-first-class §3.2 table, P0b): until
// `@finisher/agents` replaces `agent/roles/*.json`, the host files take the qualified ids they
// will have there (8J plan Decision 7), so the move changes no recorded id or hash. This is the
// one place host code names the pack or a bundled role (P0a's "no private door" debt for the
// unmoved roles): nothing authorises by either; the rest of finisherd's source never names a
// role or plugin id (gate 3, `test/agent-critic-identity.test.ts`).
/** The pack id (a function, so the one literal stays here: a constant would carry it to every caller, gate 3's taint). */
export function bundledAgentsPack(): string {
  return "@finisher/agents";
}
/** The bundled role a top-level session starts with when it names none (sub-project 7 §6.2). */
export const BUNDLED_DEFAULT_ROLE = "editor";

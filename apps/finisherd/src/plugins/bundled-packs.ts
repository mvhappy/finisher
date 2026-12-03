// The one short name host code starts an agent session with (sub-project 7 §6.2): a bare role
// name, resolved like any other by the bundled-name step (fc §4.4 step 5, `agent/definitions/
// roles.ts`), so it is `@finisher/agents:editor` while that pack is on and `NAME_UNQUALIFIED`
// naming the pack to enable while it is off (P0 Task 10). No pack or role id is written here.
/** The role a top-level session starts with when it names none. */
export const BUNDLED_DEFAULT_ROLE = "editor";

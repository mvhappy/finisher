# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status:
- (1) done: shared schema-diff.ts + drift.ts, detection wired, fake-codex writes the schema, land-plan no longer fetches the pin, CI opt-in FIN_REQUIRE_CODEX_PIN, spec §4.6 amended.
- (2) not started.

Next step: (2) trust.ts split out of cli/locate.ts: gid-80 group write, admin owners, ACL checks (ls -lend / getfacl), tests, spec §8.6/§25.4, verify on this Mac.

Blockers/questions: none.

Last verification: vitest agent-codex-schema-drift (12/12), agent-codex-detect (26/26); node --test codex-pin (16/16), check-codex-protocol (8/8); finisherd typecheck clean.

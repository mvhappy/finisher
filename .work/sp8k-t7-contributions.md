# sp8k-t7-contributions (8K Task 7, #917)

Goal: plugin.ui.contributions, the client's surface kinds (hello `ui`), every ui.* kind but ui.panels consumable.

Status:
- Stacked on sp8i-t11a-project-enablement plus T8's queued head (integration inside); 11a's plugin_project migration renumbered to plugins 0014 here (8J took 0013). On merging 11a take its side: migration list, `formatVersion` from `PLUGINS_MIGRATIONS.length`, and its two formatVersion tests (mine pin 14).
- Rust: kind:ui.* rows (14), ui.panels pending (8K Task 17), ContributesSchema gains ui, freeze rule for containers, PluginUiContributions types.
- TS: contracts plugin-ui (RPC, rule project.read), ServerHelloPayload.ui, finisherd plugins/ui/{contributions,digest,rpc}.ts, tests, bench.

Next step:
- Regen + targeted tests on olhapi-t3code under heavy; fix fallout; Codex review; full gates once; plan as-built note.

Blockers/questions:
- Submit only after 11a lands (lane a says when).

Last verification: none yet.

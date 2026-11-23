# w2-win-misc

Goal: Windows 11 rows #514, #516, #519.

Status: fixes in; Windows targeted runs pass.

Next step: Linux targeted tests and clippy; Codex review; land.

Blockers/questions: none.

Last verification: Windows: fin-workers host_windows (19, incl. the 64 MiB OOM case; fin-workers .data 0.7 MiB, was 129.5), fin-node render_facts, fin-agent-fakes lib + fake_codex + fake_codex_config pass.

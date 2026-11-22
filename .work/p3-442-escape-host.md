# p3-442-escape-host

## Goal
#442: the Windows worker and plugin escape attempts run through the job host's own launch path.

## Status
- 7C plan Task 18 decided (Fable, 2026-11-22: A1, B1 + control, C1; four plan changes).
- escape_windows drives a fin_jobhost::Host (windows_support/host.rs); placement cases + an
  unconfined control; the probe answers only in FIN_PROBE_OUT when set.

## Next step
- Codex review; Linux full set; land; close #442.

## Blockers/questions
- None.

## Last verification
- Windows (48902dacd): escape_windows 11/11, container_windows 20, node_windows 7, clippy
  (escape_windows, probe) clean; scratch run without the container attribute: both placement
  cases fail (appContainer false).
- clippy for x86_64-pc-windows-gnu --all-targets: only #449's `PluginInput`.

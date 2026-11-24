# p3-619-windows-runs

Goal: #619, the Windows runs owed for fu-l2-7g; fix what they find.
Status: chain-asset-paths fixes (a drive-relative legacy path leads nowhere; the link describe skips without the symlink privilege).
Next step: Windows rerun (chain-asset-paths; cli_asset_add with the server's answer), review, land.
Blockers/questions: cli_asset_add's 8 Windows failures at 66a250373 all fail ok(); answer not yet read.
Last verification: Windows w9 at 66a250373: fin-probe ok; agent-note, agent-note-race, project-file-link ok.

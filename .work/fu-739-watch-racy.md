# fu-739-watch-racy
Goal: #739 unchanged_registered_file_not_rehashed deterministic on Windows.
Status: a timestamp tick passes between the write and the first scan (racyMs 0).
Next step: Windows run, land.
Blockers/questions: none.
Last verification: Windows 11 workspace-watch 26/26 x3; Linux 26/26; review claude-m, no blockers.

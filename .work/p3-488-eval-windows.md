# p3-488-eval-windows

Goal: #488, packages/eval on Windows (kill, resume, server data).
Status: eval server detached on Windows (libuv's kill-on-close job took it down with a killed runner); server.test afterAll waits and retries.
Next step: Windows run of packages/eval, review, land.
Blockers/questions: none.
Last verification: Windows w9 at 66a250373: 4 eval failures and the server.test suite EPERM before the fix.

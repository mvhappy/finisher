# p3-488-eval-windows

Goal: #488, packages/eval on Windows (kill, resume, server data).
Status: eval server detached on Windows; server.test afterAll waits and retries; sessionCount retries SQLITE_IOERR (1546 IOERR_TRUNCATE while a stopped server lets go of its files), resume cleanup retries.
Next step: Windows run of packages/eval, review, land.
Blockers/questions: none.
Last verification: Windows w9 at 66a250373: 4 eval failures and the server.test suite EPERM before the fix.

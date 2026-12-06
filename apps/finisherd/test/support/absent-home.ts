// The `HOME` of the parent environment the sandbox tests hand finisherd's host and session
// sandboxes: a home that does not exist, so nothing of the machine's own home is read or granted.
// Never under `/home`: on macOS `/home` is an autofs mount (`auto_home`), where each lookup of a
// name that is not there goes to automountd and the directory service. A detection looks up dozens
// of paths under the home (the CLI home's state paths, the sandbox's deny list and the toolchain
// scan's home list), and on a loaded CI runner that made every detection take about 10 s.
export const ABSENT_HOME = "/nonexistent/finisher-test-home";

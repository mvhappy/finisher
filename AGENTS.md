# Finisher agent rules

- Prefix shell commands with `rtk`.
- Conventional Commits (`merge:` or git's own merge subject for merges), never a `wip` commit (`scripts/check-commit-messages.mjs`, in `pnpm gates`).
- A new RPC, job kind, error code or command goes in its feature module; never edit a generated index.
- During a conflicted merge, run `pnpm regen --merge` instead of resolving generated files by hand.
- Pin GitHub Actions to commit SHAs.
- No GPL/LGPL/AGPL/SSPL/EUPL dependencies in shipped code. One exception: the desktop app's browser runtime (Electron, with its open-codecs ffmpeg), shipped unmodified as a replaceable component that Finisher's code never links or calls (arch D10, §18).
- Primitive ops live only in `fin-core`, one module per op.
- TypeScript model types are generated, never hand-written.
- Non-test source files ≤ 600 lines, tests ≤ 1500.
- No cloud-only imports in this repository.
- The spec is `docs/specs/2026-11-01-finisher-architecture-design.md`.
- Client and desktop tests follow `docs/engineering/testing-client.md`; run them with `pnpm test:client`.
- Spikes, evaluations, benchmarks and scratchpads live in `archive/` (git-ignored). Only durable conclusions go into the spec.
- Evaluation data must be permissively licensed too: no NC or share-alike corpora. Committed media is allowed only for codec conformance vectors in `crates/fin-codecs/tests/data/vp9/`, listed in its `MANIFEST.json`, at most 256 KiB per file and 2 MiB in total.
- Every dependency (a Rust crate or an npm package, new or updated) must be published ≥7 days before it's locked; run `pnpm check:dep-age` (or `check:crate-age` or `check:npm-age` alone) before merging dependency changes. The one exception: a version that fixes a published advisory may be younger if it is listed with that advisory in `scripts/dep-age-allow.json` and the commit cites it; remove the entry once the version is old enough (the check says so).
- Disk hygiene (a full disk has taken a build host and its agent server down): one `CARGO_TARGET_DIR` per lane (per worktree outside lanes), outside the checkout, never used by two builds at once (binaries such as `target/debug/fin` sit at fixed paths, so a shared dir serves one worktree's stale build to another's tests): a lane hands it from one of its worktrees to the next only when the previous one's builds have stopped, and runs `node scripts/dev/target-handoff.mjs` in the new worktree before its first build there (cargo judges a path crate fresh by file times, so a worktree older than the dir's last build silently reuses the other branch's crates), and a lane's children that build at the same time each get their own dir; check `df -h` before a full build and clean first if under 25 GB free; after a branch merges, remove its worktree, its target dir and any `archive/` scratch it made; a cancelled or interrupted run cleans up what it left too.
- Processes: signal only processes you started, by PID. Never `pkill`/`killall` by name or pattern; other agents share these machines.

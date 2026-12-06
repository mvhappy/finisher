# Testing client and desktop code

The standing rule for `packages/ui`, `packages/i18n`, `packages/client-core`, `apps/client` and
`apps/desktop`. Their tests start no server and build nothing native. The settings are in
`client.vitest.config.ts`; `scripts/client-test/practice.test.mjs` proves each one.

## Levels

Use the cheapest level that can fail for the reason, and one level per behaviour:

- Pure logic: a `.test.ts`, with no server and no DOM (the `client` project, plain Node).
- Component behaviour: a `.test.tsx`, found by role and accessible name (the `client-dom` project,
  happy-dom with Testing Library). `packages/ui/src/components/Button.test.tsx` is the pattern.
- A real browser only for layout, canvas, pointer gestures, focus order, axe and pictures.

Tests live in a package's `src/` beside the code, or in its `test/`. A test names one behaviour
and must fail when that behaviour is removed.

## Refused by the runner

- a test without an assertion, and `.only` on every machine;
- a console warning or error in a `.test.tsx`, React's `act` and key warnings included. A test
  whose point is the message expects it: `vi.spyOn(console, "error").mockImplementation(() => {})`;
- a test that depends on what another left: a replaced method, a stubbed global and a stubbed
  environment value are put back before the next test, and in a `.test.tsx` the real clock too
  (fake timers a test turned on are off for the next).

## Refused in review

- a test that only asserts a double received what the test gave it;
- a snapshot of a rendered tree or a large object, or a test of a library or of the type system;
- an assertion on class names, DOM structure or private state where a role or an output exists;
- an assertion inside a condition, or a `.skip` without an issue;
- a method in shipped code that only tests call;
- a double of the repository's own module where the real one is cheap.

## Doubles and data

Doubles sit at the boundary only: the wire, the desktop bridge, the clock. Test data comes from
builders in the package's `test/support`.
No wall-clock waits (`scripts/check-test-waits.mjs`): use fake timers or an injected clock. In a
`.tsx` file, and in a helper under a package's `test/support`, the gate also counts Testing
Library's `waitFor`, `findBy*`, `findAllBy*` and `waitForElementToBeRemoved` (a real-time
deadline). Render, then flush inside `act`: advance fake timers there, or await there the promise
the code under test returns (`await act(async () => { await saved; })`). Awaited outside `act`,
the state update the promise brings is React's `act` warning, which fails the test. Then query
with `getBy*` and `queryBy*`.

## Commands

```sh
pnpm test:client                    # both client projects, nothing else
pnpm test:client:watch              # the same, rerun on change
pnpm test:client --changed          # only what the working tree's changes reach
pnpm test:client Button             # files whose path contains "Button"
pnpm test:client -t "is a link"     # tests whose name matches
pnpm test                           # everything; the server tests build the native addon first
```

## Time budget

`pnpm test:client` stays under 30 s, and a DOM test under 300 ms. The run names every test slower
than 300 ms with its time: move its logic to a `.test.ts`, or make the component cheaper to render.

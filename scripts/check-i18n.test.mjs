// check-i18n.mjs, the source rules: literals, joined messages, keys and their arguments. The
// catalogue files and the error ledger are scripts/i18n/catalogue.test.mjs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { violations } from "./check-i18n.mjs";
import { runGate } from "./gate-helpers.mjs";
import { tree } from "./i18n/fixture.mjs";

const A = "apps/client/src/a.tsx";
/** The gate's findings for a tree (not the closing lines that say what to do instead). */
const findings = (files, options) => violations(tree(files, options)).filter((line) => !/^I18N_[A-Z_]+: /.test(line));
/** The findings of one client component, without its path. */
const inComponent = (...lines) => findings({ [A]: `${lines.join("\n")}\n` }).map((line) => line.replace(`${A}:`, ""));

test("a tree that shows only messages passes", () => {
  assert.deepEqual(findings({ [A]: 'export const A = ({ t }) => <p title={t("export.title")}>{t("clips.count", { count: 2 })}</p>;\n' }), []);
});

// --- literals

test("text in JSX is refused, on the line it is written", () => {
  assert.deepEqual(inComponent("export const A = () => (", "  <p>", "    Save changes", "  </p>", ");"), ['3: I18N_LITERAL: "Save changes" in JSX text']);
});

test("a string a JSX expression renders is refused, in either branch of a condition and in a template", () => {
  assert.deepEqual(inComponent('export const A = ({ open, n, t }) => <><p>{open ? "Close" : t("export.title")}</p><p>{open && "3 clips"}{`${n} left`}</p></>;'), [
    '1: I18N_LITERAL: "Close" in a JSX expression',
    '1: I18N_LITERAL: "3 clips" in a JSX expression',
    '1: I18N_LITERAL: "${…} left" in a JSX expression',
  ]);
});

test("a literal in an attribute a person reads is refused, however short", () => {
  assert.deepEqual(
    inComponent(
      "export const A = ({ busy }) => (",
      '  <img title="Poster" alt="poster" aria-label="Poster of the clip">',
      '  <Field placeholder="search" label="Name" tooltip="undo" aria-roledescription={busy ? "busy" : "clip"} /></img>',
      ");",
    ),
    [
      '2: I18N_LITERAL: "Poster" in the attribute title',
      '2: I18N_LITERAL: "poster" in the attribute alt',
      '2: I18N_LITERAL: "Poster of the clip" in the attribute aria-label',
      '3: I18N_LITERAL: "search" in the attribute placeholder',
      '3: I18N_LITERAL: "Name" in the attribute label',
      '3: I18N_LITERAL: "undo" in the attribute tooltip',
      '3: I18N_LITERAL: "busy" in the attribute aria-roledescription',
      '3: I18N_LITERAL: "clip" in the attribute aria-roledescription',
    ],
  );
});

test("on an HTML or SVG element only the text names are read: nothing else there is text", () => {
  assert.deepEqual(
    inComponent(
      'export const A = () => <optgroup label="Recent"><input value="Untitled project" name="Save it" defaultValue="Nothing here" /></optgroup>;',
      'export const B = () => <svg:text fontFamily="Archivo Narrow" summary="two words" text="save" />;',
      'export const C = () => <my-card heading="Open" emptyState="nothing here" />;',
    ),
    ['1: I18N_LITERAL: "Recent" in the attribute label'],
  );
});

test("a component's prop that is text by its name is refused, however short, also inside the prop's object", () => {
  assert.deepEqual(
    inComponent(
      'export const A = () => <Toast text="save" message="saved" content="undo" heading="x" caption="c" hint="optional" summary="s" />;',
      'export const B = () => <Base.Menu options={{ heading: "Open" }} items={[{ caption: "open", name: "Open" }]} onPick={() => log({ message: "picked" })} />;',
      'log({ message: "picked", text: "x" });',
    ),
    [
      '1: I18N_LITERAL: "save" in the attribute text',
      '1: I18N_LITERAL: "saved" in the attribute message',
      '1: I18N_LITERAL: "undo" in the attribute content',
      '1: I18N_LITERAL: "x" in the attribute heading',
      '1: I18N_LITERAL: "c" in the attribute caption',
      '1: I18N_LITERAL: "optional" in the attribute hint',
      '1: I18N_LITERAL: "s" in the attribute summary',
      '2: I18N_LITERAL: "Open" in the property heading',
      '2: I18N_LITERAL: "open" in the property caption',
    ],
  );
});

test("a name that only ends in a text word is refused unless its value is one lower-case token, an option's name", () => {
  assert.deepEqual(
    inComponent(
      'export const A = () => <Field closeLabel="Close" doneTitle="all done" emptyText="noneYet" />;',
      'export const B = () => <Chart showTitle="hover" alignText="center" wrapText="balance" closeLabel="close" axisLabel={`on-${side}`} />;',
      'const options = { alignText: "center", closeLabel: "Close" };',
    ),
    [
      '1: I18N_LITERAL: "Close" in the attribute closeLabel',
      '1: I18N_LITERAL: "all done" in the attribute doneTitle',
      '1: I18N_LITERAL: "noneYet" in the attribute emptyText',
      '3: I18N_LITERAL: "Close" in the property closeLabel',
    ],
  );
});

test("any other prop of a component is refused only when its literal is two or more words of letters", () => {
  assert.deepEqual(inComponent('export const A = ({ n }) => <Viewer play="Play it" muted={`sound off`} emptyState="Nothing here yet." toStart={`Go ${n} back`} quit="Don\'t save (yet)" />;'), [
    '1: I18N_LITERAL: "Play it" in the attribute play',
    '1: I18N_LITERAL: "sound off" in the attribute muted',
    '1: I18N_LITERAL: "Nothing here yet." in the attribute emptyState',
    '1: I18N_LITERAL: "Go ${…} back" in the attribute toStart',
    '1: I18N_LITERAL: "Don\'t save (yet)" in the attribute quit',
  ]);
});

test("one token in a component's other prop passes whatever its case, and so does a list of tokens that are not words", () => {
  assert.deepEqual(inComponent('export const A = ({ n }) => <Viewer play="Play" side="Left" codec="H.264" sandbox="allow-scripts allow-same-origin" sizes="a.png 1x" grid={`span ${n}px wide`} of={`${n} of`} />;'), []);
});

test("where a name says text a digit is text too, on any element: a number a person reads is formatted, not written", () => {
  assert.deepEqual(inComponent('export const A = () => <Meter title="100%" label="42" summary="1 / 2"><img alt="2" aria-valuetext="50" /></Meter>;', 'const item = { label: "42" };', "export const B = () => <p>42</p>;"), [
    '1: I18N_LITERAL: "100%" in the attribute title',
    '1: I18N_LITERAL: "42" in the attribute label',
    '1: I18N_LITERAL: "1 / 2" in the attribute summary',
    '1: I18N_LITERAL: "2" in the attribute alt',
    '1: I18N_LITERAL: "50" in the attribute aria-valuetext',
    '2: I18N_LITERAL: "42" in the property label',
    '3: I18N_LITERAL: "42" in JSX text',
  ]);
});

test("punctuation alone is not text under any name, and a number is not words where the gate only guesses", () => {
  assert.deepEqual(inComponent('export const A = () => <Meter title="→" label="·" aria-label="—" offset="0 8" ratio="16 / 9" countLabel="42" rangeLabel="1 / 2"><img alt="…" /></Meter>;'), []);
});

test("a literal that names a thing to the program passes: a variant, a type, an address, an icon", () => {
  assert.deepEqual(inComponent('export const A = () => <Button variant="primary" type="button" href="/docs/Install" name="arrowLeft" dir="ltr" target="_blank" method="POST" zone="UTC" codec="H264" />;'), []);
});

test("an empty string and punctuation alone are not words", () => {
  assert.deepEqual(inComponent('export const A = ({ a, b }) => <p title="">{a}{" "}<img alt="" /> · {b}</p>;'), []);
});

test("a literal in a property that names text is refused, a default in a parameter list included", () => {
  assert.deepEqual(
    inComponent(
      'export const PANES = [{ id: "Media", title: "Media", icon: "film" }];',
      'export function Close({ closeLabel = "Close", size = "Small" }: Props) { return null; }',
      'const item = { label: on ? "pause" : "play", description: `Plays it`, tooltip: "t" };',
      'type Fixed = { label: "File" };',
    ),
    [
      '1: I18N_LITERAL: "Media" in the property title',
      '2: I18N_LITERAL: "Close" in the property closeLabel',
      '3: I18N_LITERAL: "pause" in the property label',
      '3: I18N_LITERAL: "play" in the property label',
      '3: I18N_LITERAL: "Plays it" in the property description',
      '3: I18N_LITERAL: "t" in the property tooltip',
    ],
  );
});

test("text assigned to the page is refused", () => {
  assert.deepEqual(inComponent('document.title = "Export";', 'el.textContent = "Done";', 'el.ariaLabel = "Close";', 'el.id = "Main";'), [
    '1: I18N_LITERAL: "Export" assigned to title',
    '2: I18N_LITERAL: "Done" assigned to textContent',
    '3: I18N_LITERAL: "Close" assigned to ariaLabel',
  ]);
});

test("text put on the page as markup, as children or by setAttribute is refused", () => {
  assert.deepEqual(
    inComponent(
      'export const A = () => <div dangerouslySetInnerHTML={{ __html: "<b>Save</b>" }}><p children="save" /></div>;',
      'el.innerHTML = "<b>Save</b>";',
      'el.innerText = "saved";',
      'const props = { children: "Save" };',
      'el.setAttribute("aria-label", "Close");',
      'el.setAttribute("title", `Poster`);',
      'el.setAttribute("role", "Dialog box");',
      'el.setAttribute("data-state", "Open now");',
      "el.setAttribute(name, value);",
    ),
    [
      '1: I18N_LITERAL: "<b>Save</b>" in the property __html',
      '1: I18N_LITERAL: "save" in the attribute children',
      '2: I18N_LITERAL: "<b>Save</b>" assigned to innerHTML',
      '3: I18N_LITERAL: "saved" assigned to innerText',
      '4: I18N_LITERAL: "Save" in the property children',
      '5: I18N_LITERAL: "Close" given to setAttribute',
      '6: I18N_LITERAL: "Poster" given to setAttribute',
    ],
  );
});

test("what the browser's own alert, confirm and prompt are given is refused; a method of that name is not the browser's", () => {
  assert.deepEqual(inComponent('alert("Saved");', 'if (window.confirm("Delete it?")) go();', 'const name = globalThis.prompt("Name", "Untitled");', 'agent.prompt("Cut the silence");', 'store.confirm("Delete");'), [
    '1: I18N_LITERAL: "Saved" given to alert',
    '2: I18N_LITERAL: "Delete it?" given to confirm',
    '3: I18N_LITERAL: "Name" given to prompt',
    '3: I18N_LITERAL: "Untitled" given to prompt',
  ]);
});

test("a prompt, alert or confirm the file imports or declares is not the browser's: only the global is read by its bare name", () => {
  const lines = [
    'import { prompt } from "./agent";',
    'prompt("Cut the silence");',
    'export const A = ({ confirm }) => <button onClick={() => confirm("Delete")} />;',
    'function b() { const alert = toast; alert("Saved"); }',
    'alert("Done");',
    'window.prompt("Name");',
  ];
  assert.deepEqual(inComponent(...lines), ['5: I18N_LITERAL: "Done" given to alert', '6: I18N_LITERAL: "Name" given to prompt']);
});

test("the desktop app's menus, dialogs and notifications take no literal", () => {
  const main = [
    'const menu = Menu.buildFromTemplate([{ label: "Quit", role: "quit", accelerator: "CmdOrCtrl+Q" }, new MenuItem({ sublabel: "Recent" })]);',
    'await dialog.showMessageBox(win, { type: "warning", message: "Delete it?", detail: "It cannot be undone.", buttons: ["Delete", "Cancel"] });',
    'await dialog.showOpenDialog({ buttonLabel: "import", properties: ["openFile"], filters: [{ name: "Movies", extensions: ["mkv"] }] });',
    'dialog.showErrorBox("The server stopped", "Start it again.");',
    'new Notification({ title: "Export done", body: "clip.mp4", urgency: "low" }).show();',
    'tray.setToolTip("Editor");',
    'log.info({ message: "Menu built", name: "Main" });',
  ].join("\n");
  const out = findings({ "apps/desktop/src/main/menu.ts": `${main}\n` }).map((line) => line.replace("apps/desktop/src/main/menu.ts:", ""));
  assert.deepEqual(out, [
    '1: I18N_LITERAL: "Quit" in the property label',
    '1: I18N_LITERAL: "Recent" in the property sublabel',
    '2: I18N_LITERAL: "Delete it?" in the property message',
    '2: I18N_LITERAL: "It cannot be undone." in the property detail',
    '2: I18N_LITERAL: "Delete" in the property buttons',
    '2: I18N_LITERAL: "Cancel" in the property buttons',
    '3: I18N_LITERAL: "import" in the property buttonLabel',
    '3: I18N_LITERAL: "Movies" in the property name',
    '4: I18N_LITERAL: "The server stopped" given to showErrorBox',
    '4: I18N_LITERAL: "Start it again." given to showErrorBox',
    '5: I18N_LITERAL: "Export done" in the property title',
    '5: I18N_LITERAL: "clip.mp4" in the property body',
    '6: I18N_LITERAL: "Editor" given to setToolTip',
  ]);
});

const inMain = (...lines) => findings({ "apps/desktop/src/main/menu.ts": `${lines.join("\n")}\n` }).map((line) => line.replace("apps/desktop/src/main/menu.ts:", ""));

test("options built in a constant of the file are read where a dialog, a menu or a notification is given them", () => {
  assert.deepEqual(
    inMain(
      'const options = { type: "warning", message: "Delete it?", detail: "Gone.", buttons: ["Delete"], buttonLabel: "ok" };',
      "await dialog.showMessageBox(win, options);",
      'const TITLE = "The server stopped";',
      "dialog.showErrorBox(TITLE, body);",
      'const note = { body: "clip.mp4" };',
      "new Notification(note).show();",
      'const payload = { message: "Menu built", name: "Main" };',
      "log.info(payload);",
    ),
    [
      '1: I18N_LITERAL: "Delete it?" in the property message',
      '1: I18N_LITERAL: "Gone." in the property detail',
      '1: I18N_LITERAL: "Delete" in the property buttons',
      '1: I18N_LITERAL: "ok" in the property buttonLabel',
      '3: I18N_LITERAL: "The server stopped" given to showErrorBox',
      '5: I18N_LITERAL: "clip.mp4" in the property body',
    ],
  );
});

test("the About panel's words and the app's name are read; another object's setName is not the app's", () => {
  assert.deepEqual(
    inMain(
      'app.setAboutPanelOptions({ applicationName: "Finisher", applicationVersion: "1.2.3", copyright: "All rights reserved", credits: "Made by many" });',
      'app.setName("Video editor");',
      'app.setName("Finisher");',
      'user.setName("Oleh");',
    ),
    ['1: I18N_LITERAL: "All rights reserved" in the property copyright', '1: I18N_LITERAL: "Made by many" in the property credits', '2: I18N_LITERAL: "Video editor" given to setName'],
  );
});

test("a process's title is a name for the system, not text assigned to the page", () => {
  assert.deepEqual(inMain('process.title = "finisher-main";', 'win.title = "finisher main";'), ['2: I18N_LITERAL: "finisher main" assigned to title']);
});

test("only the source of the client, the desktop app and the design system is read for literals", () => {
  const page = 'export const A = () => <p title="Pair">Pair this device</p>;\n';
  assert.deepEqual(findings({ "apps/client/vite.config.ts": 'export default { title: "Dev server" };\n', "apps/finisherd/src/http/pair.tsx": page, "packages/preview/src/a.tsx": page, "packages/client-core/src/a.tsx": page, "packages/ui/src/components/A.tsx": page, "apps/desktop/src/a.tsx": page }), [
    'apps/desktop/src/a.tsx:1: I18N_LITERAL: "Pair" in the attribute title',
    'apps/desktop/src/a.tsx:1: I18N_LITERAL: "Pair this device" in JSX text',
    'packages/ui/src/components/A.tsx:1: I18N_LITERAL: "Pair" in the attribute title',
    'packages/ui/src/components/A.tsx:1: I18N_LITERAL: "Pair this device" in JSX text',
  ]);
});

// --- escapes

test("escape: a command in <code> is not translated; a key cap in <kbd> is text, and so is an attribute of <code>", () => {
  assert.deepEqual(inComponent('export const A = ({ name }) => <p><code title="Copy">fin export <b>--to</b> {name} {"clip.mp4"}</code><kbd>Enter</kbd></p>;'), [
    '1: I18N_LITERAL: "Copy" in the attribute title',
    '1: I18N_LITERAL: "Enter" in JSX text',
  ]);
});

test("escape: a test file may hold any literal", () => {
  const text = 'render(<Button label="Save">Save</Button>);\nexpect(t("no.such.key")).toBe("x");\n';
  assert.deepEqual(findings({ "apps/client/src/a.test.tsx": text, "apps/client/e2e/home.spec.ts": 'const o = { label: "Home" };\n', "packages/ui/test/support/x.tsx": text }), []);
});

test("escape: data-* attributes are for the program", () => {
  assert.deepEqual(inComponent('export const A = () => <Button data-testid="Save button" data-state="Open now" />;'), []);
});

test("escape: a key is not a literal where a message is asked for", () => {
  assert.deepEqual(inComponent('export const A = ({ t }) => <p title={t("export.title")} aria-label={i18n.t("export.title")}>{t("export.title")}</p>;', 'const item = { label: t("export.title") };'), []);
});

test("escape: class names", () => {
  assert.deepEqual(inComponent('export const A = () => <Card className="Card wide" class="Card wide" />;'), []);
});

test("escape: ARIA states and references are tokens and ids", () => {
  assert.deepEqual(inComponent('export const A = () => <Tab aria-hidden="true" aria-live="polite" aria-labelledby="Title heading" aria-current="Page" />;'), []);
});

test("escape: what only the browser or React reads of a component's props (key, rel, how an SVG is fitted)", () => {
  assert.deepEqual(inComponent('export const A = () => <Link key="Home page" rel="noopener noreferrer"><Svg preserveAspectRatio="xMidYMid meet" /></Link>;'), []);
});

test("escape: a product's own name is written the same in every language, alone", () => {
  assert.deepEqual(inComponent('export const A = () => <a title="Finisher" aria-label="OpenAI">Finisher</a>;', 'const brand = { title: "Claude" };', 'export const B = () => <b title="Open Finisher">Finisher is open</b>;'), [
    '3: I18N_LITERAL: "Open Finisher" in the attribute title',
    '3: I18N_LITERAL: "Finisher is open" in JSX text',
  ]);
});

test("a product's name passes only as the whole value of its position: beside anything else it is part of a sentence", () => {
  assert.deepEqual(
    inComponent(
      'export const A = ({ v }) => <a title={"Finisher" + v}>Finisher {v}</a>;',
      'export const B = ({ name }) => <p>Claude {name}</p>;',
      "export const C = () => <p>{'Claude'}{'Codex'}</p>;",
      'export const D = ({ open, t }) => <a title={open ? "Finisher" : t("export.title")}><Mark /> Finisher</a>;',
      'const brands = { buttons: ["Claude", "Codex"], label: on && "OpenAI" };',
    ),
    [
      '1: I18N_LITERAL: "Finisher" in the attribute title',
      '1: I18N_LITERAL: "Finisher" in JSX text',
      '2: I18N_LITERAL: "Claude" in JSX text',
      '3: I18N_LITERAL: "Claude" in a JSX expression',
      '3: I18N_LITERAL: "Codex" in a JSX expression',
    ],
  );
});

// --- joined messages

test("a message joined to anything with + or a template, or by joining a list, is refused", () => {
  assert.deepEqual(
    inComponent(
      'const a = t("export.title") + ": " + name;',
      'const b = `${t("export.title")} ${count}`;',
      'const c = [t("export.title"), i18n.t("export.title")].join(", ");',
      'const d = (ok ? t("export.title") : name) + "!";',
      'const e = tPlugin("ns", "title") + suffix;',
    ),
    ["1: I18N_JOINED: a message joined with +", "2: I18N_JOINED: a message inside a template", "3: I18N_JOINED: messages joined as a list", "4: I18N_JOINED: a message joined with +", "5: I18N_JOINED: a message joined with +"],
  );
});

test("a message joined by concat, at the end of a chain over a list, or after its case is changed is refused", () => {
  assert.deepEqual(
    inComponent(
      'const a = t("export.title").concat(": ", name);',
      'const b = prefix.concat(t("export.title"));',
      'const c = [t("export.title"), name].filter(Boolean).map(trim).join(" ");',
      'const d = t("export.title").toUpperCase() + name;',
    ),
    ["1: I18N_JOINED: a message joined with concat", "2: I18N_JOINED: a message joined with concat", "3: I18N_JOINED: messages joined as a list", "4: I18N_JOINED: a message joined with +"],
  );
});

test("a call to t with its key in a variable is a message call: joined to anything it is refused, in a sum and in an element", () => {
  assert.deepEqual(
    inComponent(
      "const a = t(key) + suffix;",
      "const b = `${t(key)} ${n}`;",
      "export const C = ({ t, name, n }) => <p>{t(name)} {n}</p>;",
      "const d = i18n.t(ok ? key : other).concat(suffix);",
      "const e = curve.t(x) + 1;",
    ),
    [
      "1: I18N_JOINED: a message joined with +",
      "2: I18N_JOINED: a message inside a template",
      "3: I18N_JOINED: a message beside a value in one element",
      "4: I18N_JOINED: a message joined with concat",
      "5: I18N_JOINED: a message joined with +",
    ],
  );
});

test("a call to t whose first argument is a literal of another kind is not a message call: t(0.5) is arithmetic", () => {
  assert.deepEqual(inComponent("const a = t(0.5) + offset;", "const b = `${t(1)}px`;", "const c = t(-1) + t(2n) + x;", "export const D = ({ t, n }) => <p>{t(0)} {n}</p>;", 'const e = [a, b].filter(Boolean).join(" ");', "const f = name.concat(suffix);", 'const g = t("export.title").toUpperCase();'), []);
});

test("a message alone, sums and templates without a message pass", () => {
  assert.deepEqual(inComponent('const a = t("export.title");', "const b = `${t(\"export.title\")}`;", "const c = width + gap;", "const d = `${id}-${n}`;", 'const e = [a, b].join(" ");'), []);
});

test("messages side by side in one element, or a message beside text, are a joined sentence", () => {
  assert.deepEqual(
    inComponent(
      'export const A = ({ t }) => <p>{t("export.title")} {t("clips.count", { count: 1 })}</p>;',
      'export const B = ({ t }) => <label>{t("export.title")}:</label>;',
      'export const C = ({ t }) => <button><Icon />{t("export.title")}<kbd>{t("export.title")}</kbd></button>;',
    ),
    ["1: I18N_JOINED: messages side by side in one element", "2: I18N_JOINED: a message beside text in one element"],
  );
});

test("a message beside a value in one element is a joined sentence: with nothing, white space or a written string between them", () => {
  assert.deepEqual(
    inComponent(
      'export const A = ({ t, n }) => <p>{n} {t("clips.count", { count: n })}</p>;',
      'export const B = ({ t, n }) => <p>{t("export.title")} {n}</p>;',
      'export const C = ({ t, n }) => <p>{t("export.title")}{": "}{n}</p>;',
      'export const D = ({ t, n }) => <p>{t("export.title")}{n}</p>;',
      'export const E = ({ t, icon }) => <button>{icon} {t("export.title")}</button>;',
      "export const F = ({ t, n }) => (",
      "  <p>",
      '    {t("export.title")}',
      '    {" "}',
      "    {n.toFixed(1)}",
      "  </p>",
      ");",
    ),
    [
      "1: I18N_JOINED: a message beside a value in one element",
      "2: I18N_JOINED: a message beside a value in one element",
      "3: I18N_JOINED: a message beside text in one element",
      "4: I18N_JOINED: a message beside a value in one element",
      "5: I18N_JOINED: a message beside a value in one element",
      "8: I18N_JOINED: a message beside a value in one element",
    ],
  );
});

test("a message beside an element passes, also one that is shown on a condition, and so does a message in an element of its own", () => {
  assert.deepEqual(
    inComponent(
      'export const A = ({ t }) => <button><Icon /> {t("export.title")}</button>;',
      'export const B = ({ t }) => <button>{t("export.title")}{" "}<Icon /></button>;',
      'export const C = ({ t, busy }) => <button>{busy && <Spinner />}{t("export.title")}{busy ? <Dots /> : null}</button>;',
      'export const D = ({ t, icon, n }) => <button>{icon}<span>{t("export.title")}</span>{n}</button>;',
      'export const E = ({ t }) => <button>{/* the name */}{t("export.title")}</button>;',
    ),
    [],
  );
});

// --- keys

test("a key that is used but absent from the catalogue is refused, where it is used", () => {
  assert.deepEqual(findings({ "packages/client-core/src/status.ts": 'export const s = (i18n) => i18n.t("export.titel");\n', [A]: 'export const A = ({ t }) => <p>{t?.("clips.none")}</p>;\n' }), [
    'apps/client/src/a.tsx:1: I18N_KEY_MISSING: "clips.none" is not in the catalogue',
    'packages/client-core/src/status.ts:1: I18N_KEY_MISSING: "export.titel" is not in the catalogue',
  ]);
});

test("a plugin's key is its own catalogue's, not this one's", () => {
  assert.deepEqual(inComponent('const a = tPlugin("@acme/looks", "pane.title");'), []);
});

test("a key that is present but unused is refused, where it is declared", () => {
  assert.deepEqual(findings({}, { uses: ["export.title", "clips.moved"] }), ['packages/i18n/messages/en/core.json:6: I18N_KEY_UNUSED: "clips.count" is used nowhere']);
});

test("a key counts as used when product source writes it whole: in a call or in a table, never in a test", () => {
  const files = {
    [A]: 'export const A = ({ t }) => <p>{t("export.title")}</p>;\n',
    "apps/desktop/src/main/menu.ts": 'export const ITEMS = [{ id: "moved", key: "clips.moved" }];\n',
    "apps/client/src/a.test.tsx": 'expect(t("clips.count", { count: 1 })).toBe("1 clip");\n',
  };
  assert.deepEqual(findings(files, { uses: [] }), ['packages/i18n/messages/en/core.json:6: I18N_KEY_UNUSED: "clips.count" is used nowhere']);
});

test("arguments that differ from the message's are refused: missing, extra or misnamed", () => {
  assert.deepEqual(
    inComponent(
      'const a = t("clips.count");',
      'const b = t("export.title", { count: 1 });',
      'const c = t("clips.moved", { who, count, to });',
      'const d = t("clips.moved", { who, "count": 2 });',
    ),
    [
      '1: I18N_ARGUMENTS: "clips.count" takes { count }, given none',
      '2: I18N_ARGUMENTS: "export.title" takes none, given { count }',
      '3: I18N_ARGUMENTS: "clips.moved" takes { count, track, who }, given { count, to, who }',
      '4: I18N_ARGUMENTS: "clips.moved" takes { count, track, who }, given { count, who }',
    ],
  );
});

test("the declared arguments pass in any order, and what the gate cannot read is left to the type checker", () => {
  assert.deepEqual(inComponent('const a = t("clips.moved", { track, who: name, count: n });', 'const b = t("clips.moved", values);', 'const c = t("clips.moved", { ...rest, who });', "const d = t(key);"), []);
});

// --- the gate as it is run

test("a failing gate names the file, the line and the rule, then says once what to do instead", () => {
  const root = tree({ [A]: 'export const A = () => (\n  <p>\n    Save <b title="Now">now</b>\n  </p>\n);\n' });
  const gate = runGate("./check-i18n.mjs", ["--root", root]);
  assert.equal(gate.code, 1);
  assert.equal(
    gate.out,
    [
      'apps/client/src/a.tsx:3: I18N_LITERAL: "Save" in JSX text',
      'apps/client/src/a.tsx:3: I18N_LITERAL: "Now" in the attribute title',
      'apps/client/src/a.tsx:3: I18N_LITERAL: "now" in JSX text',
      'I18N_LITERAL: a person reads this, so it is a message: add a key with a description to packages/i18n/messages/en/<area>.json, run `pnpm regen`, and show it with t("<key>").' +
        " A number or a unit is an argument of a message, formatted by Intl (formatters(locale)); a format or codec name comes from data, not from a literal in the view; a command goes in <code>.",
      'I18N_LITERAL: if it is not text, say so by its place: one token in a component\'s prop that is not named for text (variant="primary", triggerKey="Enter"), a data-* attribute, or a table of keys under a name that is not text (labelKey).',
      "",
    ].join("\n"),
  );
});

test("the closing line of a joined message names the ways out: an argument, an element of its own, another name for a function that is no message call", () => {
  const out = violations(tree({ [A]: 'export const A = ({ t, icon }) => <button>{icon} {t("export.title")}</button>;\n' }));
  assert.deepEqual(out, [
    "apps/client/src/a.tsx:1: I18N_JOINED: a message beside a value in one element",
    "I18N_JOINED: word order differs between languages: pass the value to the message as an {argument} (ICU has plural and select; a list is formatters(locale).list)," +
      ' or, when the neighbour is a node such as an icon, give the message an element of its own: <span>{t("<key>")}</span>.' +
      " Any function called t or tPlugin is read as the message call, so curve.t(x) + 1 is refused too: one that is not the message call takes another name.",
  ]);
});

test("a passing gate says nothing", () => {
  assert.deepEqual(runGate("./check-i18n.mjs", ["--root", tree()]), { code: 0, out: "" });
});

test("a file that does not parse fails the gate by its name and line, and is told where the scanner's syntax is listed", () => {
  const out = violations(tree({ [A]: "export const A = () => <p>;\n", "apps/client/src/b.ts": "const a = 1;\n@sealed\nclass B {}\n" }));
  assert.equal(out.length, 3);
  assert.match(out[0], /^apps\/client\/src\/a\.tsx:1: I18N_PARSE: /);
  assert.match(out[1], /^apps\/client\/src\/b\.ts:2: I18N_PARSE: /);
  assert.equal(out[2], "I18N_PARSE: fix the syntax; if the repository now uses syntax the scanner does not read (a decorator, `import defer`), add its plugin to parseSource in scripts/i18n/source.mjs.");
});

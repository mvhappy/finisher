# Sub-project 9: frontend and Electron — Design

- **Status:** approved by the owner on 2026-12-05, with the answers recorded as O17 to O20 (revision 3). Draft 2
  answered an independent review of draft 1 (§18). No code is written before the implementation plan is approved.
- **Outcome (arch §24 row 9):** editor, libraries UI, timeline, transcript view, branch bar, conversation, review
  mode; macOS, Windows and Linux packaging. **Narrowed by the owner (O17):** this sub-project packages the desktop
  app for macOS on Apple Silicon; the Windows and Linux desktop apps follow in a later sub-project.
- **Parents:** the architecture spec (`2026-11-01-finisher-architecture-design.md`, "arch"), the first-class plugins
  spec (`2026-11-15-plugins-first-class-design.md`, "fc"), sub-project specs 4 to 8 ("sp4" … "sp8"; "pl" is the
  plugins one), and `sub-project-9-release-checklist.md`.
- **Words:** the *client* is the web app. The *desktop app* is the Electron program around it, and its *main
  process* is where its privileged code runs. *Kernel UI* is what the client builds in; *feature UI* is what
  plugins contribute. fc calls the kernel UI "the shell"; this document avoids that word. The *host* is whichever
  of the client and the main process draws or decides something on a plugin's behalf.

## 1. Goal, scope and boundaries

**Goal.** One web app that a browser and the desktop app both load, in which a person points agents at their
footage, watches them cook drafts on branches, reviews and picks one, and finishes it by hand; and a thin desktop
app that starts the server and confines plugin panels, shipped first for macOS on Apple Silicon (O17) and built
so that Windows and Linux are added without a redesign.

**In scope**

1. The client: home, the Cook and Edit workspaces, the Review layout, the companion layout, settings, the plugin
   manager, every trust dialog, the renderer for the `ui.*` vocabulary, and the web panel host.
2. The desktop app: server start and self-pairing, the window fronts and panel protocols, the host and panel
   sessions, the panel views with their watchdog and drop shield, windows, menus, environments (local, remote,
   SSH), updates. It is built and tested on macOS (O17); everything that differs by OS sits behind a named seam.
3. Packaging for macOS on Apple Silicon, and every item of the release checklist that does not need another OS:
   its packaging items and its contract gate for renames (#541), which the action registry of §6.2 shares.
4. The feature UI of bundled plugins that fc assigns here: the `@finisher/ui-defaults` pack (theme, keymap,
   layouts) and the rail items of the bundled plugins that own Templates, Captions, Effects and Generate, all
   written in the public vocabulary. Text and Lottie, and Audio, get no rail entry in this sub-project (plan P8,
   owner 2026-12-05): no bundled plugin owns them and the contract's four host-drawn browsers have no kind for
   them. Text is added by a kernel action and audio files live in Media; their entries come with sub-project 11's
   Lottie templates and presets.
5. The server and core additions the client cannot work without (§12).
6. The first-run privacy screen: the diagnostics notice and the training question (arch §21, §21.1).
7. Everything multi-language support needs except translations (O18, §11.1), and the project's content language
   (O19).

**Out of scope, with the owner**

| Item | Where |
|---|---|
| QA gate, critic, review markers, the shareable review page | sub-project 10 |
| The rest of onboarding (sample tour, guided model downloads), signing identities, notarisation, the release itself, the Linux real-desktop rows (#812, #246), a first-party light theme | sub-project 11 |
| The Windows and Linux desktop apps: their packages, installer steps (the AppArmor profile, the Windows network filter, the error-reporting exclusion), WSL servers, Linux launch switches, and the desktop suite's runs on those systems (O17) | a later sub-project, with the Linux rows of sub-project 11 |
| The stream design for server-rendered frames (O20) | sub-project 11 |
| Native mobile, hosted cloud, a remote job-input materialiser | sub-project 12 or later |
| Types, validation, server calls and pure predicates of headless UI | 8K (it writes no Electron code and no pixels) |
| Generation providers and their cost rules | 8G |

## 2. Decisions

### 2.1 Owner decisions taken for this design

| # | Decision | Record |
|---|---|---|
| O1 | **Panels follow the plugins spec as written.** The web client admits panels with `panelEgress` behind the high-risk warning; a panel may use 256 MiB and a window 1 GiB; at most 8 live panels a window (fc §5.8, §5.16, §14.0 Q7; arch §24 (b)). | owner 2026-12-05 |
| O2 | **The look is `@finisher/ui`'s, the ergonomics are CapCut's.** The design system built with the website (grey "room" surfaces, true black for picture only, amber for the person's own cut, five hues reserved for agent branches) is kept; layout, density, the magnetic timeline and the simplicity come from CapCut. `packages/ui` alone (not the website) lands on the integration branch as this sub-project's first task, with the defects its own review recorded fixed: the contrast of disabled buttons and of field hints, the field's focus colour and missing read-only look, and small buttons below the minimum target size. | owner 2026-12-05 |
| O3 | **Two workspaces per project: Cook and Edit.** Cook holds a prompt, library picks and a gallery of agent drafts. Edit is the editor of arch §17. A project with no cut opens in Cook, one with a cut opens in Edit. | owner 2026-12-05 |
| O4 | **The first milestone is "watch agents cook"**: desktop app, self-pairing, home, preview, a read-only timeline, the conversation with approvals, the branch bar and compare. Hand editing is the second. | owner 2026-12-05 |
| O5 | **The client compositor is the default preview on every client that can mount it,** Linux included. Server frames are used only when the mount refuses (`PREVIEW_UNSUPPORTED`) or the device is lost twice. This answers sp6 §29.6. | owner 2026-12-05 |
| O6 | **The app opens on a home screen**: new project, cook from a library, recent projects as cards, libraries with their indexing state, the server switcher. A relaunch returns to the project that was open. | owner 2026-12-05 |
| O7 | **Narrow screens get a companion layout,** not the editor: the Cook gallery, playing a draft, the conversation, approvals, review decisions and comments. The full editor needs 1024 px and is designed for 1280 px. | owner 2026-12-05 |
| O8 | **v1 ships dark only,** with a high-contrast dark variant. Everything is drawn from tokens. A first-party light theme is sub-project 11's. | owner 2026-12-05 |
| O9 | **The training question may be deferred and is never asked again unprompted.** Three equal buttons, none selected: Share, Don't share, Decide later. | owner 2026-12-05 |
| O10 | **Full docking.** A person can drag any pane or panel to any dock zone, float it, and save named layouts; the layout editor and the keymap editor both ship. | owner 2026-12-05 |
| O11 | **All six dock zones work in v1,** `window:secondary` included: any pane, the preview too, can be moved to a second OS window of the same project. | owner 2026-12-05 |
| O12 | **Direct manipulation covers the everyday set; the command palette covers everything.** No command needs a private door. | owner 2026-12-05 |
| O13 | **One project per window; several windows may be open.** | owner 2026-12-05 |
| O14 | **Quitting stops everything.** Closing the last window quits the app and its embedded server. If agent runs or exports would be interrupted, a dialog lists them first. | owner 2026-12-05 |
| O15 | **Review is a layout inside Edit,** not a third workspace. | owner 2026-12-05 |
| O16 | **No remote job-input materialiser in v1** (arch §6.7's question for this sub-project). Jobs run on the server that holds the project. | owner 2026-12-05 |
| O17 | **macOS on Apple Silicon first; the other desktops later.** This sub-project builds, tests and packages the desktop app for macOS arm64 only. The Windows and Linux desktop apps move to a later sub-project. The web client and the code stay cross-platform, and CI keeps running on Linux. This narrows arch §24 row 9. | owner 2026-12-05 |
| O18 | **Everything for several languages is prepared; no translation is made.** English is the only language shipped. Adding a language must need a catalogue file and nothing else (§11.1). | owner 2026-12-05 |
| O19 | **A project's content language is a model field, added with this sub-project's project settings** (arch §17.1's open item). It is a format change. | owner 2026-12-05 |
| O20 | **Server-rendered frames keep their per-frame URLs in v1.** The stream design sp6 §7.3 owes is taken with the Linux rows in sub-project 11. | owner 2026-12-05 |
| O21 | **Every agent and every review of this sub-project runs on Fable.** | owner 2026-12-05 |

### 2.2 Constraints taken as given

D10 (Electron, thin, one web app), D19 (Electron and web in v1), D31 and D32 (minimums, distribution), D33 (i18n),
D34 (diagnostics), D35 (bundled Node 26.13.1, `runAsNode` off; the main process proves as `console` and pairs a
device for the app), D42 and D44 (per-author review, per-person undo), D49 to D51 and D53 (client contract,
additions, error catalogue, gate on scopes), the Linux plan of record (AV1 proxies unless hardware H.264 decode
is reported, arch §27.2's switches, the server-rendered fallback; under O17 it reaches this sub-project through
the web client in a Linux browser and through CI), the export floor of 1.0x realtime (owner
2026-12-05, #823), fc §5 for plugin UI, and 8G's owner decisions on paid generation, which live in 8G's plan on
its own branch until it lands.

### 2.3 Design choices made here

These are technical and were settled by the author. The plan may revise one with a recorded reason.

| # | Choice | Why |
|---|---|---|
| X1 | Three packages and two apps: `packages/ui` (to be landed from the website branch), `packages/i18n`, `packages/client-core`; `apps/client` and `apps/desktop`. | The website and the editor share `ui`; `client-core` has no React in it, so the companion layout, tests and a later mobile client reuse the stores. |
| X2 | Vite builds the client; TanStack Router and Virtual; no global state library. | Arch §17 names the stack; the bundler is this sub-project's to choose. |
| X3 | Messages are ICU, formatted at run time through one formatter for first-party and plugin catalogues; first-party keys are a generated type. The client's catalogue holds a message and a fix for every error code and reason, and a gate fails when the contracts' error list has a code the catalogue lacks. | Plugin catalogues and error codes arrive as data, so a compile-only library cannot serve them, and the server's own `fix` strings are English text the client may not show (arch §17.1). The library is `intl-messageformat` (BSD-3-Clause), measured against Lingui's core: both format plurals, select and nested arguments, load a catalogue they have never seen and use no `eval`, at 10.1 kB against 9.3 kB gzipped. It won on three counts: it installs 4 packages where Lingui's run-time path installs 34 (its core depends on its Babel macro plugin); a broken or incomplete message throws, so the formatter falls to the next language, where Lingui prints the raw message or drops the value; and its parser's typed tree serves the generated key types, the argument gate and the pseudo-locales. This amends arch §17.1's "tree-shakable message functions" (§17). |
| X4 | Docking uses one MIT docking library under a zone model of our own; a secondary window is a child window of the same renderer. | One React tree, one store and one connection per project, wherever a pane sits. The candidate is `dockview`; the plan confirms it. |
| X5 | The desktop app is built with `electron-builder`. Updates use `electron-updater`'s logic over a transport the main process owns, on Node's HTTP stack. | One tool covers the DMG now and the Windows and Linux packages later. Chromium's resolver refuses every name but loopback (fc §5.8), and the updater's own default transport is Chromium's, so it must be replaced, and a test holds that. |
| X6 | **Each window has a front**: a loopback HTTP listener in the main process that serves the bundled client and forwards `/rpc` and media to that window's server, local or remote (§8.2). | The page, its socket and its media are then one origin, which the server's origin and resource policies and the preview engine's isolation need. The page only ever talks to loopback. Server verification happens in one place, and SSH forwarding is the same mechanism. |
| X7 | In the web client a panel's package comes from **a second listener of `finisherd`: the same name and certificate, its own port.** | 8K serves panels on a listener of their own and never on the API's port; keeping that keeps plugin files out of the client's own origin (fc U3). A self-hosted server still needs only one name and one certificate. |
| X8 | Closing the last window quits on macOS too. | O14: the server stops with the app, so an app with no window would be a stopped editor in the Dock. |

## 3. Product shape

### 3.1 Rules of simplicity

1. One primary action a view (the amber button). Cook's is **Cook**; Edit's is **Export**; Review's is **Merge**.
2. Colour means an agent touched it. A branch's hue follows it everywhere: its chip, its draft card, its
   conversation, its changed clips.
3. Picture is the only true black and always the largest thing on screen.
4. Nothing advanced is shown until asked for: the palette, docking, plugin settings and keymaps are one step away
   and never in the way.
5. Every state names its fix. Errors arrive as codes with typed details (D51); the client's catalogue gives each
   its words and its fix (X3).

### 3.2 Map

```
Home ──► Project ──► Cook  (prompt, libraries, drafts gallery)
  │                   │ open a draft
  │                   ▼
  │                  Edit  (layouts: Edit, Review, saved ones)
  ├──► Libraries
  ├──► Plugins
  └──► Settings (privacy, providers, devices, servers, keys, appearance, media)
```

Under 1024 px the same routes render the companion layout (§5.12).

### 3.3 The kernel UI, as a closed list (fc §5.11 item 2)

Home; Cook; the preview and transport; the timeline; the transcript view; the inspector's frame and its clip,
caption and template sections; the branch bar and compare; the conversation and the needs-you tray; the Review
layout's Changes pane; the Jobs pane and the export dialog; the Media rail entry and libraries; the Plugins rail
entry and the plugin manager; the command palette; settings; the docking frame with its layout and keymap
editors; the first-run privacy screen; the connect and pairing screens; every trust dialog. Everything else is
feature UI and is built from the vocabulary. This extends fc §5.2's list (§17).

## 4. Architecture

### 4.1 Processes

```
desktop app (Electron main)                    browser
  ├─ starts finisherd on bundled Node             │
  ├─ holds the device key, mints tickets          │ holds a non-extractable WebCrypto key
  ├─ a front per window: http://127.0.0.1:<p>/    │ https://<server>/  ──► client page
  │    serves the client, forwards /rpc + media   │
  ├─ fin-frame://, fin-panel:// panel views       │ sandboxed iframes from the panel listener
  └─ verified connection to each server           │
                 └──────── one WebSocket to /rpc per project window ────────► finisherd
```

The main process has no domain logic (D10). What it adds to the page is a small, typed bridge: `ticket()`, the
environment list, window and menu commands, panel-view geometry, file dialogs, update state. The page never
holds a credential, and `ticket()` is bound to the window's own environment, never to one the page names.

### 4.2 The client

- **`client-core`** wraps what exists: `@finisher/preview`'s WebSocket client, `PreviewSession`, `PendingQueue` and
  `Presence`, and `fin-wasm`'s `Session`. It adds the calls the client lacks (agents, review, libraries, jobs,
  plugins, render, templates, capabilities, thumbs, waveform), each typed from the contracts.
- **State (arch §17).** One store per subscription. A project store is fed by committed ops replayed through
  `fin-wasm` and by the pending queue; components read through selectors and re-render only for the items that
  changed. `Session.apply` returns only a revision today, so §12 asks for the changed ids. Agent sessions,
  reviews, jobs, libraries and presence each have a store on their own stream, and each follows its own stream's
  recovery rule: the op stream refills from the log, `agent.watch` resumes from its last node, a lagging job or
  review watch reads the list again, and presence simply skips states.
- **Edits.** Every edit is proposed through the pending queue and committed with `commitGuarded`, so
  `tx.minSchemaVersion` is always sent (D49). A drag draws through `setTransient` and presence, and proposes its
  ops once, on drop: one transaction a gesture.
- **Scopes, not kinds (D53).** What is shown or enabled is asked of `mayCall`; the server still decides.
- **Text (D33).** No literal strings. The server sends codes and parameters; agents' free text is content and is
  shown as written.
- **Limits the client lives within.** A device may hold 8 sockets and 8 media streams on a server, shared by all
  its windows. A ninth project window on one server is refused with a message naming the limit. A media stream
  that is refused shows the poster and retries; the gallery and thumbnails never hold a stream they are not
  playing.

### 4.3 Design system

`@finisher/ui` supplies tokens, type roles and components. The client maps fc §5.6's closed token table onto those
tokens, so a plugin theme and the first-party themes go through one engine. Locked tokens (trust dialogs, plugin
attribution chrome, destructive actions, focus rings) are set after any theme and cannot be changed by one.
Components the editor adds live in `packages/ui` when the website could use them and in `apps/client` when not.
The base stylesheet panels may load (`/_finisher/base/v1.css`, fc §5.16) is generated from the same tokens.

## 5. The client, screen by screen

### 5.1 Home (O6)

- **Top:** New project; Cook from a library.
- **Recent projects:** cards from `project.list` with the name, when it was last opened, whether it is available,
  and a dot when an agent is working or an approval waits (from the agent session and approval lists). A poster
  frame and the duration need the addition in §12; until then a card shows the name on the room grey.
- **Libraries:** each with its indexing progress, online or offline state, and a search across libraries (§5.9).
- **Server switcher:** the environments this client knows, the connected one's name and state.
- **Setup card,** until dismissed: which agent providers are signed in, whether a library is added, which models
  are still downloading. Each line links to its fix. It is a card, not a wizard.

### 5.2 Cook (O3)

- **Composer:** what to make, which libraries or folders to draw from, the format (9:16 by default), how many
  drafts, and saved prompts as starting points (`agent.savedPrompt.list`). The role, model and budget sit behind
  one disclosure.
- **Starting a cook.**
  - From a saved prompt: `agent.savedPrompt.run` with the prompt's own parameters. The bundled `make-shorts`
    prompt is the default; its `count` is "how many drafts", 3 by default, within the bounds the prompt declares.
  - From free text: `agent.session.start` with the role, mode, budget, the text and a `ClientContext`.
  - Library and folder picks travel in the prompt text as mentions carrying their ids, which the agent resolves
    through `fin`. No typed carrier is added in v1.
  - §12 asks for `context` on `agent.savedPrompt.run`, so a saved prompt started from Edit knows the selection.
- **Plan first** starts a `plan` session, which has no branch and makes no drafts. When its plan arrives, "Cook
  this plan" starts a new session in `draft` mode with the plan as its prompt.
- **A cook is one root agent session.** Its drafts are the agent branches of that session and its descendants. The
  client starts no fan-out of its own.
- **Gallery:** one card a draft, grouped by cook, in the branch's hue. A card shows a poster or a hover scrub, the
  duration, the agent, and one state: cooking (with the agent's current step), needs you (an approval waits),
  ready, changes requested, conflict, merged, rejected. Only one card plays at a time (§4.2's limits).
- **Card actions:** Open (Edit, in the Review layout), Compare with main, Merge, Reject. Merge and Reject are the
  review calls of §5.6; nothing here is a second path.
- **Drafts bin:** files the agents left in the workspace (`workspace.watch`), with "use in project".

### 5.3 Edit

The default layout is arch §17's: the rail and its browser on the left, the preview in the centre, the inspector
and the conversation on the right, the timeline below, the branch bar across the top.

**Kernel panes.** Preview, Timeline, Transcript, Inspector, Conversation, Media, Changes (review), Jobs. Each is a
dockable pane. The preview exists exactly once a project.

**Preview.**
- `mount` with the compositor (O5). On `PREVIEW_UNSUPPORTED` the client mounts the fallback and says so in a
  notice that names what is missing; on `GPU_DEVICE_LOST` the player remounts once and then falls back.
- Transport, timecode, zoom and fit, safe zones for the target platform, and the player's notices
  (`codecFallback`, stalls) as quiet status text.
- Direct manipulation: move, scale, rotate and crop the selected item with handles; text is edited in place.
- Plugin handles and tools draw through the same gesture layer (§6.3). A toolbar zone beside the preview holds
  the selection tool, the kernel tools and plugin `ui.tools`.

**Timeline.**
- The main track is magnetic: clips close up on delete and make room on insert. Overlay tracks sit above it, audio
  below, captions on their own track.
- By hand (O12): select, multi-select, move, trim, split, delete, duplicate, snapping (playhead, edges, markers),
  speed, volume and fades, track mute, lock and hide, zoom, and undo and redo.
- The playhead and scrolling never re-render items: they move by transform from the player's clock. Items are
  virtualised by time and track. Waveforms, thumbnail strips and filmstrips come from the `wave`, `thumbs` and
  `strip` recipes, re-minted on error or drawn from sprite sheets where a grid would pass 64 images.
- **Live op highlighting:** when another author's commit changes the branch on screen, the changed items flash in
  that author's hue, and an agent's presence shows where it is working. Other people's playheads and selections
  are drawn from presence; hiding one's own is a toggle (sp5 §9).
- **Read-only states** are drawn on the branch chip and as a banner, each with its fix (§9).

**Transcript view.** A toggle on the bottom pane swaps the timeline for the transcript: words by speaker, the word
under the playhead marked. Clicking seeks; selecting words and pressing delete cuts them from the main track;
typing corrects a caption's text without moving its timing. It is the same selection and the same ops as the
timeline.

**Inspector.** Sections follow the selection: clip (transform, crop, speed, audio), caption (text, style,
animation), template (its slots), then plugin sections (`ui.inspectors`). Parameters are drawn by one schema-form
component from the server's parameter specs; the palette and plugin settings pages use the same component.

**Command palette (O12).** On the reserved chord `mod+shift+p`, and on `mod+k` in the default keymap. Every
command of the registry and of installed plugins, with a generated form for its arguments, the keys bound to it,
and the same confirmation any writing plugin command gets.

**Undo (D44).** Undo and redo act on the person's own stack for the branch. An agent's work is undone from its
conversation ("Roll back to here" on a run, `agent.session.rollback`); a conflict fails the whole rollback and says
which change blocked it.

### 5.4 Branch bar

- A chip a branch: `main` in amber, agent branches in their hues, with a state (running, needs you, ready, changes
  requested, conflict, read-only) and the count of changes against its parent.
- Click to view a branch; the chip's menu holds compare, review, merge, archive and "open its conversation".
- **Compare:** A and B in the preview, as a wipe or side by side, in step. Frames for the other branch come from
  `eval.frame`.
- A branch with several writers (D42) shows them as stacked dots; review is per author.

### 5.5 Conversation and approvals

- **Sessions:** a list for the project with the session tree (depth and descendants as sp7 §6.3 bounds them). The
  header shows the role, mode, provider, state and a usage meter against the budget.
- **Nodes:** every kind of sp7 §3.2 has a renderer; unknown kinds render as a neutral row (D51). Deltas are not
  stored and the server does not throttle them today, so the client coalesces them to at most 20 paints a second.
- **Transaction cards:** an agent's commit is a card naming what changed. Selecting it selects those items and
  seeks to them; "Roll back to here" sits on the run.
- **Prompting:** while a run is live the box steers; otherwise it prompts. Interrupt is always one key away. The
  attached `ClientContext` (selection, playhead, visible range, branch) is shown as a chip the person can remove.
- **Approvals are trust dialogs** (fc U5): a card in the conversation and an entry in a window-wide "needs you"
  tray with a count, plus an OS notification when the window is not focused. They are drawn with the locked
  tokens, their actions live under `trust.` and can be bound to no key. The card's text is the server's, never
  the agent's. It offers only the answers the server offers, shows its expiry, and can be answered from any
  paired device.
- **Plugin cards and reveals (fc §5.15):** a command's result may render as a card; a reveal an agent asks for is
  a suggestion the host draws and never takes focus.

### 5.6 Review layout (O15)

- Opening a draft from Cook, or "review" on a chip, switches Edit to the Review layout: compare in the preview,
  the Changes pane on the right, changed items marked on the timeline.
- **Changes pane:** one row a change with its state (`willMerge`, `alreadyPresent`, `dropped`, `excluded`,
  `dependsOnSkipped`, `conflict`) and comments. Each change is decided accept, reject or left pending
  (`review.decide`). Rejecting a change drops it for good at once, so the row asks before it sends. A stale list
  offers refresh and refuses a decision until refreshed (`REVIEW_STALE`).
- **Decisions on the whole review:** Merge, Request changes, Reject and Dismiss, on the branch bar. Merge reports
  whether the target moved and whether the branch was archived. The auto-merge switch is shown as unavailable
  until sub-project 10 (`AUTO_MERGE_UNAVAILABLE`).
- The person can fix something by hand without leaving the layout; that is an ordinary edit on the branch.

### 5.7 Export

- **Dialog:** templates from `media.templates` (an unsupported one is shown with its reason and fix, for instance
  `av1-web` where no H.264 encoder exists), the range, the destination. A dry run lists refusals with their fixes
  and warnings (`EXPORT_ASPECT_FIT`, `EXPORT_QUALITY_LOW`, `LEVEL_RAISED`) before anything starts.
- **Progress:** a job in the Jobs pane and in the title bar, with its phase (audio measure, audio encode, video,
  verify), frames done, speed as a multiple of realtime and time left. Speed and time left are computed by the
  client from the frame count, because no realtime factor reaches it. Audio phases have their own progress, so
  the bar never stands still before video starts.
- **Honest waits.** On a machine at the 1.0x floor an export takes as long as the video. Before starting, the
  dialog shows the expected time from this server's last measured exports when it has any. Editing continues
  while an export runs. Quitting warns (O14).
- **Ends:** done (reveal, play, the report's warnings), cancelled, failed with its code and fix. A run that fell
  back to another encoder says that it started again from the beginning.

### 5.8 Plugins, trust and generation

- **Rail (fc §5.2):** Media and Plugins are kernel; every other entry is a bundled plugin's `ui.railItems`,
  written here (§1 item 4). No bundled plugin's id appears in client code. A rail item opens one of the
  contract's four host-drawn browsers (styles, templates, effects, presets), which the client draws. The entries
  are Captions and Templates, then Effects when 8H's plugin lands and Generate with 8G (plan P8, owner
  2026-12-05).
- **Plugin manager:** installed plugins with their state, per-project enablement and the reason, updates with the
  permission diff, registries, and settings pages generated from each plugin's schema. After an app update that
  widens a bundled plugin's permissions, the one-time notice with the diff (fc, owner 2026-11-30).
- **Trust dialogs are the host's alone** (fc §5.1 U5): install plans, permission prompts, approval cards, project
  trust, panel egress, pairing, sign-in, `server.stop`. The client draws them, in the browser as in the desktop
  app; they use the locked tokens, sit above every view, and their actions live under `trust.`. The install plan
  puts third-party code first, then each permission with its risk and the diff, the licence, sizes and warnings.
  "Agents may call this plugin unasked" is a tick the person sets; it returns to asking when an update widens
  `net` or `secrets`.
- **Customisation (8I):** the "why is this the default?" view, profiles, and "let this plugin's surfaces edit this
  project".
- **Generation (8G).** The Generate pane is a bundled plugin's declarative pane. The client supplies what it
  needs from the host: the estimate on the button, sent as the call's ceiling and refreshed when stale; the
  charge when the job ends; today's spend against the server's cap in the pane and in settings; "may still be
  charged" on a cancelled call; "enable" and "set key" fixes on a disabled provider. An agent's paid call is an
  approval card showing the cost with no "remember" choice. `gen.spend` is a tick box when a phone or a web
  client is paired. A generated asset shows its provenance, which never includes the prompt.

### 5.9 Libraries

A library's page lists its files with their index state, searches (text and semantic) across one or all
libraries, and shows offline and online state with the reason. Adding, mapping and removing a library are
person-only calls. Mapping follows the order sp5 §7.8 fixes. Indexing progress is the `library.watch` stream.

### 5.10 Settings

- **Privacy:** the diagnostics switch with its basis (set by you, by the environment, or the default), the
  training answer, purge and export of what was recorded, and a project's collection flag (never, or the
  default). The "what we collect" page says in plain words, among the rest, that agent conversations stay on the
  server for resuming until the session is deleted or its retention ends, and that purging or exporting recorded
  data does not touch them (sp7 §12.1).
- **Providers (sp7 owner decision 7):** for each agent CLI its detection, version, sign-in state, account label
  and the exact terminal command to sign in; no sign-in inside the app. One OpenRouter key field per server and
  per project. One local endpoint with "test connection".
- **Devices and pairing:** offer a pairing (QR and link, with the warning that a link is a credential), approve
  or reject pending ones by their safety code, rename and revoke devices, the audit list.
- **Servers:** this client's environments; add by pairing link or SSH; `TLS_PIN_MISMATCH` explained with
  re-pairing as its fix.
- **Keys and appearance:** the keymap editor (search, rebind, conflicts listed, reserved chords shown as fixed),
  keymaps from packs, the theme, saved layouts, reduced motion, and the interface language (§11.1).
- **Media:** the codec capability report in plain words: what this machine decodes and encodes in hardware, which
  export templates that allows, and the fix where one is missing (arch §21).
- **Project:** trust (each hook shown with the hash), enabled plugins, review policy, and the content language
  (O19): the language of speech and captions, which picks the speech models, caption fonts and shaping. It is
  separate from the interface language. Left unset, the language is detected as today.

### 5.11 First run (O9)

One screen before home, once per server data:

1. **Diagnostics:** what is recorded (metadata only), that it stays on this machine in v1, and the switch,
   on by default (D34).
2. **Training:** what it would add, in plain words, and three equal buttons with none selected: Share, Don't
   share, Decide later. "Decide later" leaves the answer undecided, so nothing is recorded. The question is never
   raised again by the app; it stays in Settings, Privacy. The answer is sent only from a person's device.

### 5.12 Companion layout (O7)

Under 1024 px: the Cook gallery, a draft's player, the conversation with approvals, the Changes list with
decisions and comments, and the needs-you tray. No timeline editing, no docking, no panels. Of the plugin
vocabulary it renders cards, toasts, badges and status items; panes, inspector sections, overlays, tools and
panels are not shown. This is also the answer to fc §5.11 item 9 for the later mobile client. It is the same app
and the same routes, not a second client.

### 5.13 Connecting and pairing

- **Desktop:** nothing to do for the embedded server (§8.1). Adding another server is Settings, Servers.
- **Browser:** `finisherd`'s `/pair` page (behind `browserLink`, on a `webpki` route only; sp5 §5.2) pairs the
  browser as a device, shows the safety code to compare, and then loads the client.
- **Pairing links:** the desktop app registers `finisher://pair` with the OS. Opening one shows the pairing
  dialog (a trust dialog naming the server and its key) before anything is redeemed; pasting the link into
  Settings does the same.
- **Device key:** a non-extractable WebCrypto key in the browser; in the desktop app the platform keychain, and
  where no keychain answers (a Linux session without a secret service) a file only the user can read, with
  Settings saying which of the two holds it. A lost key means pairing again, said plainly.

## 6. Layouts, keys and the gesture layer

### 6.1 Docking (O10, O11)

- **Zones:** `left`, `right`, `bottom`, `top`, `floating` and `window:secondary` (fc §5.7).
- **Two shapes, one seed.** A pack's `ui.layouts` entry stays what fc §5.7 types: zones, the surfaces in each and
  a size fraction, never coordinates. That shape cannot hold tab groups, splits inside a zone, the active tab or
  a float's place, so a person's arrangement is a richer document of the client's own: per zone, tab groups split
  along the zone's axis with fractions and an active tab. Choosing a pack layout seeds an arrangement from it;
  after that the arrangement is the person's.
- **Where it is kept:** named arrangements are the person's, in the user layer on the server (§12), so they
  follow the person between devices. The pixel bounds of floats and of the second window are kept per device.
- **By hand:** drag a tab to a zone, a group or out to float; choose "move to second window" for
  `window:secondary`; double-click a tab to maximise; every pane has "reset layout".
- **First-party layouts:** Edit and Review, from the `@finisher/ui-defaults` pack. A plugin can never move, size,
  focus or raise its own surface.
- A surface whose plugin is absent is skipped; a zone a client lacks falls back to the surface's default zone.

**The second window.**
- One a project, a child of the main window, same renderer, store and connection. It closes with the main window
  and its panes return to their last zones.
- For the panel count and the memory budget the two OS windows are **one window**: they share a connection.
- The pane that holds the preview is driven by the clock of the window it is in; moving the preview remounts the
  player on that window's clock. While a second window is open the main window is exempt from background
  throttling, and §10 has a budget row for the preview playing in the second window with the main one covered.
- Key routing (§7.1) covers the second window's contents as well.
- In the web client it is a pop-up window. A panel moved there reloads, because a frame cannot change documents;
  in the desktop app its view moves without a reload.

### 6.2 Actions and keys

- **Action registry:** every kernel action has an id, a title key, a default chord, a palette flag and a
  `whileInPanel` flag. It is exported from the contracts so plugin menus and keymaps can name host actions.
  Renames and retirements go through the gate the release checklist owes for `fin` commands (#541), built here
  for both.
- **Resolution** is 8K's pure function over the layers. The client and the main process call it; neither has a key
  table of its own beyond the reserved chords.
- **Default keymap:** CapCut's where CapCut has a key, shipped as the default pack's keymap; other keymaps are
  packs.

### 6.3 Gestures (fc §5.12)

The host owns the pointer. One gesture layer serves kernel tools and plugin `ui.tools` and `ui.handles`: the six
gestures with their three options, hit testing, snapping, the cursor set and the six coordinate spaces. No plugin
code runs during a gesture (U8); a gesture ends in one transaction; arrow keys nudge; Escape returns to the
selection tool.

### 6.4 Declarative surfaces

A component for each element of the closed vocabulary, the closed expression form evaluated in the client, and
each kind's placement: status items, badges, toasts, panes, cards, inspector sections, overlays, rail items,
menus. Every plugin surface sits in host chrome naming its plugin. A surface writes only through `plugin.ui.act`;
when the server asks for confirmation the client draws it (plugin, the command's own title, the resolved
arguments) and sends `plugin.ui.confirm`. The answer is exactly `plugin.command.run`'s (fc §5.9).

fc §5.4 leaves three questions to this sub-project's plan: whether surfaces receive `ClientContext`, whether host
context and `context.get` take its shape, and whether a command run from a surface carries one. They change 8K's
contract while 8K is in flight, so they are settled in the plan with 8K's lane, not here (§16).

## 7. Panels

### 7.1 Desktop app (fc §5.8, §5.16)

The main process wires 8K's shared tables into Electron and adds nothing to the rules:

- one `WebContentsView` and one in-memory partition per instance; the frame document at `fin-frame://shell`; the
  package at `fin-panel://<hash>.<name>.<publisher>/`, headers passed through unchanged, with a test of the
  longest legal id;
- the stops, in order: the partition's request filter, the navigation guard, the black-hole proxy with the
  denying handlers, the app-wide resolver rules, the host session's filter (§8.2);
- **keys and focus:** one `before-input-event` hook on every window's contents and on every panel view; Escape and
  reserved chords never reach a panel; the main process carries Tab between views;
- **overlap:** a panel's view is hidden or shrunk whenever a host menu, popover or trust dialog would be drawn
  under it, and a panel is never placed over the preview;
- **drop shield (release gate, #965):** during any drag a host overlay covers every panel view; a panel receives
  ids only; a `DownloadURL` drag out is refused;
- **watchdog:** samples every 400 ms with the OS's metric; over 1 GiB a window it unloads the largest panel, then
  any over 256 MiB, leaving a placeholder with the reason and "reopen"; a ninth open is refused;
- a hidden panel without `keepAlive` is torn down after 5 minutes.

### 7.2 Web client (O1, X7)

- The handshake names `ui.panels` and `panelEgress`. A panel marked `egress: required` shows the high-risk
  warning first; accepting calls `plugin.ui.acceptEgress`; stale and refused answers are shown with their codes.
- The panel loads in the same sandboxed iframe, with the page's own `frame-src` and a `MessageChannel`. Its files
  come from the panel listener (X7): a second listener on the same name and certificate, never the API's port.
  §12 lists what the server owes for that: the listener on a remote route, answers to the frame's requests, and a
  header variant for a page that is cross-origin isolated. If the listener cannot be reached (a reverse proxy
  that forwards one port), panels are refused with that reason and its fix; nothing else in the client depends
  on it.
- Chords the panel does not handle are forwarded (`keys.forward`) and honoured only for host actions that do not
  write.
- The warning says what the web client cannot stop: WebRTC and DNS leave the page, no memory budget binds, and a
  focused panel can withhold Escape. Only the count of 8 applies.

### 7.3 Acceptance

On macOS in this sub-project, and on each further desktop OS when it is added (O17), in the desktop app's suite: `resolver_rule_acceptance`, `host_session_filter_acceptance`,
`panel_cors_loads_acceptance`, `os_file_drop_on_panel_reaches_host_only`,
`host_element_drop_on_panel_reaches_host_only`, `panel_cannot_read_dropped_file_contents`,
`drag_types_not_exposed_to_panel`, focus return and Tab order with real key events, and session growth under
open and close churn. Panels stay `preview` on an OS until the drop tests pass there. The macOS permission-prompt
row that pl §24.4 could not run without a packaged app is run here.

## 8. The desktop app

### 8.1 Start and stop

- **Start:** spawn `finisherd` on the bundled Node with an allow-listed environment and the layout spike (c)
  measured; read `auth/console.key`, prove as `console`, pair a device for the app, keep its key (§5.13), and
  hand the page tickets. Fuses: `runAsNode` off.
- **A server already running on the same data** (left by a crash of the app): the main process proves as
  `console`; if the server is this app's version it is adopted, otherwise it is stopped and started again.
- **The server never outlives the app unnoticed.** `finisherd` started by the app exits when the app's process
  goes away, by a signal the two share that needs no clean shutdown.
- **Per-OS seams (O17).** What differs by OS is behind a named interface with the macOS side built and the
  others specified: key storage, the memory metric, launch switches (Linux's are arch §27.2's), the parent-death
  signal, installer steps, the update trust root. No other code may test the platform; a lint holds that.
- **Quitting (O13, O14, X8).** A window is a project or home. Closing the last one quits.
  - If the embedded server has live agent runs or exports, a dialog lists them with what is lost (a run is
    interrupted and keeps its branch; an export starts again from the beginning next time) and offers "keep
    working" or "quit and stop". It also says so when other devices are connected to this server.
  - Indexing, proxies and analysis are not listed: they stop quietly and are taken up again at the next start.
  - The main process stops the server as `console`, which needs no code, waits up to a deadline, then ends the
    process it started, by its process id.
  - At an OS logout or shutdown no dialog can hold, so the same stop runs without one.
  - A remote server is never stopped by closing its window. Stopping one from the app is the `server.stop` dialog
    of sp5 §5.4: the app is a device there, so it fetches the challenge and sends the code.
- **Human-only operations** that lived in the console (sp5 §4.6) have their place in the app: consent, purge and
  export of recorded data, takeover, relocate, library changes, credentials, pairing, devices, audit, settings,
  review policy, plugin install and removal.

### 8.2 Window fronts and servers (X6)

- **A front per window.** The main process binds `127.0.0.1` on a random port for each window. The front serves
  the bundled client with the cross-origin isolation headers the preview engine needs, and forwards `/rpc` and
  media to that window's server. The page, its socket and its media are one origin.
- **What a front accepts:** only requests whose `Host` is its own, whose `Origin` (when present) is its own, and
  which carry a secret the main process planted as a cookie in that window's session. Another local process, a
  page in the person's ordinary browser and a DNS-rebinding page are all refused before anything is forwarded,
  so none of them can spend the server's pre-authentication budgets.
- **Each window has its own session,** whose filter admits that window's front and nothing else. A window on one
  server cannot reach another window's front. This replaces the custom app scheme in fc §5.8 item 5 and in 8K's
  host-filter table (§17).
- **Forwarding** rewrites `Host` and `Origin` to what the server's own policy expects, because the front has
  already made that check.
  - Local server: its loopback listener.
  - Remote server: the main process resolves the name and connects with Node's TLS, verified by the kind of
    route (sp5 §5.5): an identity route by the key pinned at pairing; a `webpki` route in the normal way, so a
    renewed certificate is not an alarm; and the server's `envId` on both. A mismatch is `TLS_PIN_MISMATCH`,
    never a silent reconnect.
  - SSH: a forward to the far loopback listener, then as local. WSL comes with the Windows app.
- **Names (fc §5.11 item 14):** updates are fetched by Node in the main process; sign-in and any external page
  opens in the system browser after the app shows the address. A test asserts that no code of the app uses
  Chromium's network stack for a named host.

### 8.3 Updates

- The server and workers are locked to the app's version, so an update restarts the server; it is offered, never
  applied while runs or exports are live.
- **What is trusted:** on macOS the OS signature with a check of the publisher. Specified for later (O17): the
  same on Windows; on Linux a signed update manifest verified in the main process against a key the app carries,
  with the verification code the registry already uses. A hash that comes from the same host as the file is not
  a trust root.
- An unsigned or ad hoc build never applies an update; it only reports that one exists.
- Node does not use the OS's proxy settings. When the feed cannot be reached the app says so in Settings and
  honours the usual proxy environment variables.

## 9. Contract and read-only states the person sees

| State | Shown as |
|---|---|
| `EDIT_TOO_NEW` | that edit alone is reverted with "this server needs an update for that"; the project stays writable |
| `SERVER_TOO_OLD` | a lasting banner, read-only, "update the server" |
| a breaking step ahead | read-only, "update Finisher to edit" |
| `PROTOCOL_MISMATCH` | the connect screen names both ranges and which side to update |
| a dropped pending edit | the edit reverts with a notice saying why (resync, history changed); no re-apply list (owner 2026-11-23) |
| `HISTORY_REWOUND`, reconnects, `ENGINE_BUSY`, timeouts | resync and retry quietly; a connection indicator, not an error |
| server unreachable | cached projections read-only; edits are not queued offline (arch §21) |

A project is read-only for one reason at a time, the `reason` of `PROJECT_READ_ONLY` (sp4 §3.7). Each gets its
words and its action:

| Reason | Action offered |
|---|---|
| `CHAIN_FORK`, `CONFLICT_COPY` | explains that two histories exist and links to the recovery procedure; no one-click fix |
| `NEWER_FORMAT` | update Finisher |
| `OLD_LAYOUT` | open with the version that made it, or create the project again |
| `IMPORT_ERROR` | the error's own fix; "rebuild" when the database is at fault |
| `LEASE_LOST` | reconnects by itself; takeover if it cannot |
| `LEASE_HELD` | names the holder; wait, or take over after a confirmation that says what the other server loses |
| `CATCHING_UP` | a progress note that clears by itself; "rebuild" after a failed seed rebuild |

A moved project folder is offered "relocate" at open, with the same confirmation.

## 10. Budgets and how they are held

Arch §17's budgets have no measurement in the tree outside the preview harness. This sub-project adds them.

| Budget | Measured by |
|---|---|
| First paint under 1.5 s | a trace of the packaged client's cold load on the reference Mac (D31's minimum); a loose bound on every CI push |
| An op visible in a LAN client within 100 ms | commit through `fin`, time to the item's change on screen |
| 5,000 items | a generated project: load, scroll, zoom and select stay within frame budget |
| 60 fps scrubbing, A/V within one frame | the preview harness's rows, run inside the real editor layout, with the largest plugin overlay load of fc §6.4 |
| The same, with the preview in the second window and the main window covered | the same rows in that arrangement (§6.1) |
| The front's cost (X6) | throughput and added latency of media through a front against a direct connection |
| Panel memory | the watchdog's own samples under open and close churn |

Strict bounds gate on real hosts under `FIN_STRICT_TIMING=1`; loose bounds gate every push, as 6F does. The
client-gates job keeps passing: the files in the skew pin's seam list stay where they are, or the pin moves in
the same change. The fallback preview runs in CI on every push, since it is the path a failing desktop takes.

## 11. Accessibility, diagnostics, languages

- **Accessibility (arch §21):** every kernel pane and every vocabulary element is keyboard-operable with a
  visible focus ring; the timeline and transcript have a keyboard model (move between items, extend selection,
  nudge, trim); roles and labels for screen readers; reduced motion; text contrast at WCAG AA in both dark
  themes; focus returns to where it was when a panel or a dialog closes.
- **Diagnostics (arch §21.1):** `ui.*` events of metadata only: app start with the client kind and viewport
  class, actions by registry id and source (pointer, key, palette, menu), workspace and layout changes, error
  codes shown, and `preview.stats`. The kinds are reserved today with empty payloads, so §12 asks for theirs.
  Commits from the client carry the UI as their actor.

### 11.1 Languages (D33, O18)

The test of readiness: **a new language is one catalogue file.** A test adds a made-up locale from a fixture and
checks that it appears in the language setting and renders, with no other change.

- **One catalogue for everything a person reads:** the client; the desktop app's native menus, dialogs and
  notifications; the installer and the update prompts; error codes with their fixes (X3); the first-party
  packs' titles. Messages are ICU, with plurals, select and arguments; keys are semantic; every key carries a
  description for translators.
- **No literal reaches the screen.** The lint covers JSX text, attributes and `aria-*` from the first commit, in
  the client and in the desktop app's main process. A gate fails on a key used but missing from the source
  catalogue, on a key present but unused, and on a message whose arguments differ from its declared ones.
- **Choosing the language.** The interface language is a person's setting (Settings, Appearance), "follow the
  system" by default, resolved through a fallback chain (`pt-BR` to `pt` to `en`). The picker lists exactly the
  locales that have a catalogue, so it shows English alone at launch. A catalogue loads on demand; switching
  needs no restart. It is separate from a project's content language (O19). Catalogues are found by language,
  script and region subtags, and the chain never crosses scripts: `zh-TW` reads `zh-Hant` and then English, never
  a Simplified `zh`. CLDR's regional parents are not followed in v1, so `es-MX` does not read an `es-419`
  catalogue.
- **A missing or broken message.** A message that is missing from the shown language, or that cannot be
  formatted, falls to the next language of the chain, for that key only. A raw key is never shown; where no
  language has the message, nothing is shown. A fallback to another language is silent, since it is how a
  partial translation works: a key a translation lacks is reported nowhere while running and by no gate today
  (`check-i18n` reads a translation for unknown keys, syntax and arguments, not for the keys it lacks), and is
  found as source-language text when that language is shown. Reported once to diagnostics are a key that no
  language of the chain has, a message that is not ICU and one that cannot be formatted.
- **Formatting.** Numbers, dates, durations, relative times, file sizes, lists and sorting go through `Intl`
  with the active locale. Timecode is locale-independent. No string is built by joining pieces.
- **Layout.** Logical CSS properties everywhere and the document's direction set from the locale, so a
  right-to-left language needs no layout change; a lint refuses physical properties. Layouts hold 40 % longer
  text. No text in images or icons. Icons that imply direction mirror.
- **Scripts.** The interface font stack names fallbacks by script, so Cyrillic, Greek, CJK, Arabic, Hebrew and
  Indic text renders in system fonts where the brand faces lack it. Text input works with input methods:
  composition is never interrupted by a shortcut or a re-render, in the transcript, captions and every field.
- **Pseudo-locales in CI.** `en-XA` (accented, 40 % longer) and a right-to-left pseudo-locale render every
  screen in visual QA, plugin surfaces included, and catch literals, truncation and physical layout.
- **Plugins.** A plugin's catalogue is served with its contributions and formatted by the same formatter under
  its own namespace; a missing key falls back to the plugin's source language, never to a raw key.
- **Translators' kit.** The catalogue with descriptions and a screenshot per key from the visual QA run is an
  artefact of the build, so a translation can be made later without reading code.

## 12. Additions outside the client

Approving this design approves these as work of this sub-project. Each wire change is additive.

| Addition | Where | Why |
|---|---|---|
| Serve the client bundle with its isolation headers | `finisherd` | the web client loads from the server's origin |
| The panel listener on a remote route; answers to a sandboxed frame's requests; a header variant for a cross-origin isolated page, naming the web client's origin as the frame's ancestor | `finisherd`, with 8K's Task 17 | X7, §7.2 |
| Changed ids from an apply | `fin-wasm` `Session` | selectors must not re-read the whole timeline per op at 5,000 items |
| `ui` in the client's `server.hello`, with the surface kinds and gestures it renders | the client; 8K built the server side | fc §5.10 |
| The action registry export and the rename and retire gate (#541) | contracts (generated), scripts | fc §3.8, §5.11 items 2 and 11; the release checklist |
| A user-layer value holding a person's named arrangements | 8I's key table | §6.1 |
| `context` on `agent.savedPrompt.run` | contracts, `finisherd` | §5.2 |
| Optional `poster` and `duration` on `project.list` entries | contracts, `finisherd` | §5.1 |
| Payloads, with field classes, for the `ui.*` events and `preview.stats` | `fin-core` events | D34's closed payload enum; §11 |
| A release build ignores `FIN_NODE_BINARY_DIR`; the checkpoint worker ships beside `control/db.ts`; `fin-workers` ships beside `fin-node`, ready to be signed | packaging | the release checklist |
| A project's content language as a model field (O19): a schema step, with the skew pin moved in the same change; it fills the `contentLanguageOf` seam, and a request's own language still wins | `fin-core` model, generated types, `finisherd` | arch §17.1 |
| A person's interface language as a user-layer setting | 8I's key table | §11.1 |

The installer steps for Linux and Windows (the AppArmor profile, the network filter, the error-reporting
exclusion; sp7 §25, sp5 §6.12) move with those desktop apps (O17).

### 12.1 Personal keys

The two user-layer values above, `ui.arrangements` (§6.1) and `ui.locale` (§11.1), are **personal keys**: rows
the kernel key table marks `personal`. Only the table makes a key personal. No request, plugin, pack or project
can declare one.

- **Who writes one.** A person's own device, with the person present, writes a personal key at the `user` layer
  through `customise.set` without `settings.admin`. Nobody else gains anything. The console writes one as it
  writes any key: it holds `settings.admin` and confirms with its code. An agent session, an MCP client, a
  plugin, `fin`, and a device's key used from a process an agent session started are refused, as they are for
  every other key. Every other check of the call still runs: reach, the policy stage and the audit. Every other
  key keeps `settings.admin`.
- **Where it lives.** The `user` layer only. A personal key is never project-settable. The `server`, `local` and
  `project` layers, a profile and a pack's suggestion never carry one, and one found there is ignored. The
  server's managed settings may lock it. An agent never reads one.
- **What it holds.** `ui.arrangements` is a JSON object of the client's own, at most 32 KiB and 16 levels deep.
  Its size is the UTF-8 bytes of the value as JSON indented by two spaces, which is the form the layer's file
  holds. One function in the contracts package measures it, and the server's check and the client both call it.
  Over the cap the call is refused with `CUSTOMISE_VALUE_TOO_LARGE {key, max, size}` and nothing is written.
  `ui.locale` is a well-formed language tag of at most 64 bytes; unset, the client follows the system. The
  server reads nothing else into either value, so the client checks what it reads back: an arrangement against
  its own schema, and a tag against the languages it ships, falling back when none matches.
- **What a write costs.** A write of the value the layer already holds changes nothing: the file is not
  rewritten and no audit row is added. The server decides this only after the checks it can make without
  writing (the file reads, it is not full, its folder takes a file); failing one of those, the stored value is
  refused exactly as any other value is. A known limit: when the file fails only as it is written (no room on
  the disk, a file that cannot be replaced), the stored value is answered as unchanged and any other value is
  refused, so a refusal there says the value is not the stored one. A caller cannot bring that about, and the
  value is one every paired device reads. Two
  documents with the same keys in another order are two values. Writes are not otherwise limited in rate, so
  the client saves when an edit settles, not while it is under way.
- **What a refusal says.** The `user` layer is a key of the server's settings file. A holder of
  `settings.admin` is told every failure of a write whole: the file's path and why. A caller without the scope
  is told nothing of the file by default. It is told whole only the refusals made from its own request: a value
  of the wrong kind or over the cap, a locked key, a project named for the `user` layer, a busy queue. When the
  file stands in the way (it does not read, cannot be written, or is full) it gets the same code in fixed
  words. Any other failure is answered `INTERNAL` in fixed words. What is withheld is written to the server's
  log with the code, the key and the caller's id, never the value, so whoever administers the server can see
  why the write failed.
- **A known limit.** The `user` layer is one document a server, not one a person. Every paired device shares
  these values: a device reads what another wrote, a write replaces the whole value, and the last write wins.
  With one owner a server this is the intended behaviour. Storage per person is not built.

## 13. Packaging

- **Target (D32, O17):** a DMG for macOS arm64. The Windows installer and the Linux packages follow later; the
  build configuration is written per target so that adding one adds a section, not a rewrite.
- **Contents:** the pinned Electron with its open-codecs ffmpeg, unmodified and replaceable (AGENTS.md's one
  exception); the Node 26.13.1 binary; `finisherd`'s production tree laid out as spike (c) measured; `fin-node`,
  `fin-workers`, `fin-sandbox-exec`; the client bundle; notices assembled from the real target and feature
  closure, with a test of the packaged notices.
- **This sub-project** produces installable builds, signed ad hoc or unsigned, a pipeline that takes real
  identities as inputs, and the update mechanism proven against a local feed with a test key. **Sub-project 11**
  supplies the identities, notarises, proves an update end to end on signed builds (on macOS the apply step
  needs a stable identity) and releases.
- macOS packages are built on a Mac.

## 14. Testing and gates

- Unit and component tests beside the code; stores are tested without React.
- End-to-end with Playwright against a real `finisherd`, in headless Chromium and both Electron builds, as the
  client-gates job already does.
- The desktop app's acceptance suite (§7.3, §8) on macOS, including a front that refuses a foreign
  `Host`, a foreign `Origin` and a request without the window's secret.
- Visual QA in both pseudo-locales and both dark themes; an accessibility pass on every screen; the language
  gates of §11.1.
- The budgets of §10.
- Every dependency passes the licence and seven-day age gates before it is locked. Model types stay generated.
- Reviews: an independent review for each batch; an additional security review for anything touching the
  fronts, sessions, filters, panel hosts, server verification, key storage, pairing or the updater. Reviewers
  and implementers alike run on Fable (O21).

## 15. Milestones

| # | Milestone | Holds |
|---|---|---|
| M0 | Foundations | `packages/ui` landed; `client-core`, `i18n` with the gates and pseudo-locales of §11.1, the client and desktop skeletons; the server serves the client; lint, visual and budget harnesses in CI; self-pairing; the window front with its tests and its measured cost; resolver rules; the per-OS seams |
| M1 | Watch agents cook (O4) | first-run privacy screen, home, Cook, preview with the compositor as default, read-only timeline, conversation and approvals, branch bar and compare, contract and read-only states |
| M2 | Finish by hand | timeline editing, transcript view, inspector, palette, undo, export and the Jobs pane, docking with all six zones, layout and keymap editors |
| M3 | Review, libraries, plugins | Review layout, libraries, the declarative renderer and gesture layer, the default pack and the bundled rail items, plugin manager and trust dialogs, generation, settings with the content language |
| M4 | Panels and reach | the desktop panel host with its gates, the web panel host and listener, the companion layout, remote and SSH servers, pairing pages and links, devices |
| M5 | Package | the macOS DMG, the update mechanism, the release checklist, the translators' kit, the desktop suite on the packaged app |

M0 is sequential. After it, M1 to M5 are split into lanes by pane and by area of the desktop app; each milestone
ends with a run a person can judge.

## 16. Risks and open items

**Risks**

1. **The compositor on unmeasured Linux (O5).** #812 and #246 are still open, so the fallback must stay healthy
   (§10).
2. **Scope.** Full docking with a second window (O10, O11) and the panel hosts are the largest items. They are
   placed after the product's point is visible (M1) and do not block it.
3. **Sessions never freed.** A panel's partition lives until quit; growth under churn is measured in M4 and may
   force a cap on opens per run of the app.
4. **The front (X6)** carries media as well as calls. Its cost is measured in M0 before anything is built on it;
   if it fails its budget, the alternative is a server-side admission of one app origin, which is a change to
   `finisherd`'s origin policy and needs its own security review.
5. **The web panel listener (X7)** asks a self-hosting person to expose a second port. Where they cannot, the web
   client has no panels; everything else works.
6. **8K is in flight.** The client renders what 8K produces; tasks here that need #921, #924, #926 to #933 or
   #965 are ordered after them, and §6.4's three questions are settled with its lane.
7. **8G's plan is not on the integration branch yet.** §5.8's generation items follow that plan as it lands.
8. **The updater's transport and trust (X5, §8.3)** rest on library behaviour not yet run here; the plan's first
   packaging task is a spike of exactly that.

9. **Other desktops later (O17)** means their S-UI1 runs, launch switches and installers are unproven until
   then. The per-OS seams (§8.1) and CI on Linux keep the code honest in between.

**Questions for the owner**

Draft 2's questions are answered: the platforms (O17), the content language (O19) and server frames (O20).
Still the owner's, with no action now: the signing identity (an Apple Developer ID team), which sub-project 11
supplies.

## 17. Amendments this design asks of other documents

Applied in this branch once the design is approved:

- **arch §17:** the layout gains the Cook workspace and the home screen (O3, O6); Review is a layout (O15); full
  docking (O10, O11).
- **arch §17.1:** messages are formatted at run time; the library is chosen by this sub-project's plan (X3); the
  content language becomes a model field (O19).
- **arch §24 rows 9 and 11, and §21's Distribution row:** the desktop app ships for macOS on Apple Silicon first;
  the Windows and Linux desktop apps follow later (O17).
- **sp6 §7.3:** the stream design for server-rendered frames moves to sub-project 11 (O20).
- **arch §6.7, sp5 and sp6 where they repeat it:** no remote job-input materialiser in v1 (O16).
- **arch §21,** Onboarding row: the privacy screen is this sub-project's, the rest sub-project 11's (O9).
- **sp6 §29.6 and arch §27's closing note:** the compositor is the default provider (O5); the code flag changes
  with M1.
- **fc §5.2:** the kernel UI list of §3.3.
- **fc §5.7:** a person's arrangement is a client document seeded by a layout contribution (§6.1).
- **fc §4.3, §4.8 and §9:** the `personal` key flag, the one exception to `settings.admin` on
  `customise.set`, and `CUSTOMISE_VALUE_TOO_LARGE` (§12.1).
- **fc §5.8 item 5 and 8K's host-filter table:** the app's origin is the window's front, not a custom scheme
  (§8.2).
- **fc §5.8 "Served by the host" and 8K Task 17:** the panel listener may serve a remote route for web clients
  that named `panelEgress`, with the header variant of §12 (X7).
- **fc §5.11:** items 1, 2, 4, 9, 10, 11, 13 and 14 answered by §7.2, §3.3, §6.1, §5.12, §5.3, §6.2, §7.1 and
  §8.2 here.

## 18. Review record

- **Draft 1, independent review (2026-12-05):** 20 findings, 2 blocking. (1) A page on a custom scheme could not
  reach `finisherd`: its origin policy refuses opaque origins and its media is same-origin only. Fixed by the
  window front (X6, §8.2). (2) Serving web panels from the API's origin contradicted 8K's separate listener and
  put plugin files in the client's origin. Fixed by X7. The others: the front's own checks; verification by
  route kind; the updater's transport and trust roots; the two layout shapes; the undefined cases of quitting;
  how a cook starts; the full read-only table; what `project.list` holds; the kernel list and approvals as trust
  dialogs; obligations of fc, sp5, sp6, sp7 and the release checklist that draft 1 missed; the second window's
  clock, keys and limits; stream recovery rules and the delta rate; the socket and stream limits; wording.
- **Revision 3 (2026-12-05):** the owner approved draft 2 and answered its questions: O17 to O21, §11.1.

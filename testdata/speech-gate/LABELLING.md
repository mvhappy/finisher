# Labelling guide

This guide is for the owner, who labels the speech gate's reference set (8C Task 23; the rules are in `PROTOCOL.md`).

- **How much:** about **600 words per language**, in en, de, es, fr, uk and pt.
- **Time:** about 2–3 hours per language at a careful pace. Labelling is untimed.
- **Order:** do one language at a time.
- **No second pass:** each clip is labelled once. There is no agreement check, and nothing scores the labels until they have been on integration for 7 days.

## Start

You need a checkout of this branch and a browser on the same machine as the tool. Use Chrome or Firefox: Safari may not decode MLS's Ogg Opus.

```sh
export FIN_SPEECH_FIXTURES=<a cache directory outside the checkout>   # e.g. ~/models-cache/speech-fixtures
node scripts/speech-label/serve.mjs --langs en,de,es,fr     # or one language: --lang en
```

The tool checks every clip of the languages by SHA-256 and fetches any that is missing. The first run of a language downloads its corpus archive: LibriSpeech is 0.7 GB; MLS is 2.6–31 GB per language. Then the tool prints a link like `http://127.0.0.1:<port>/?token=…`. Open that link exactly: nothing answers without the token. With several languages, the page has a language switch at the top left; each language's labels and drafts are kept apart. A language with no clips yet (uk and pt until their draw) cannot be listed; add it to `--langs` once it is drawn, and restart.

Without more flags the token changes every run. **To keep one link across restarts**, give a token file and a fixed port:

```sh
node scripts/speech-label/serve.mjs --langs en,de,es,fr --port 8737 --token-file <a private directory>/token
```

The first run creates the token file (readable only by you, in a directory only you can open); every later run reuses it. A token file that others can read is refused. Keep the link private: anyone with it can save labels.

**From another machine.** The tool always listens on 127.0.0.1 only. Either forward the port (`ssh -L 8737:127.0.0.1:8737 <that machine>`) and open the `127.0.0.1` link, or put an HTTPS proxy on the same machine in front of it, reachable only from your own private network (never from the public internet), and tell the tool its address with `--public-origin https://<proxy host>[:<port>]`. The tool then also answers requests for exactly that host and origin, still with the token, and refuses any other host or origin. The proxy must pass the browser's Host header through unchanged (`tailscale serve` does; nginx, for one, needs `proxy_set_header Host $host`), or every save is refused. With a token file the tool prints the link without the token; the token is the file's content.

Your unsaved work is kept as a draft in the browser, per language and clip, for the address you opened. A restart of the tool keeps both the saves and the drafts, as long as you open the same address (the same proxy origin, or the same `--port`).

**uk and pt** also need Common Voice 27.0, which needs your account. Do this once per locale:

1. Accept the Mozilla Data Collective's terms. They forbid trying to identify the speakers.
2. Download `cv-corpus-27.0-2026-09-11-uk.tar.gz` (and the `-pt` one).
3. Import each archive, then draw its language:

```sh
node scripts/speech-fixtures.mjs import common-voice <downloaded file>   # refused unless its SHA-256 is the pinned one
node scripts/speech-labels.mjs draw --lang uk                             # likewise pt
```

The draw follows `PROTOCOL.md`'s fixed seed and rule, so it comes out the same for anyone who runs it. Commit the `clips.json` change it makes together with your labels. Also record in `corpora.json` the date you accepted the terms (`terms.accepted: true`, with the date).

## What a word's times are

- **Start** = the first audible energy of the word's first phone.
- **End** = the last audible energy of its last phone.
- **Whose times:** yours. From `PROTOCOL.md` revision 2, a clip you have not saved yet opens with pre-filled marks from a Montreal Forced Aligner run (its seed). They are a starting point, not an answer: check every word against the conventions below, move what is off, and skip what you would skip anyway. A word the seed leaves unmarked needs your marks. The tool shows no other model output, and you should not look at Finisher's own transcripts or alignments for these clips.
- **When unsure,** listen at 0.5× (tick **0.5×**; the pitch drops, which is expected) and look at the spectrogram.
- **A word that runs into the next**, with no gap: put the boundary where the sound changes. One word's end may equal the next word's start; they may not overlap.
- **Breaths, clicks and silence** are not part of a word.

## When not to guess: skip

Mark a word **skip** rather than guess, and choose a reason:

- `overlap`: another voice or sound covers it;
- `noise`: noise hides its edges;
- `inaudible`: you cannot hear where it starts or ends;
- `other`: anything else. Use it sparingly.

A skipped word has no times. Skipped words are left out of the hit rate and reported separately.

**If more than 10 % of a clip's words are skipped, the clip is excluded.** When you save it, the tool names the next clip to label in its place, marked **label this clip next**. Replacements come from a fixed order, and only that clip can be saved. At most 20 % of a language's clips may be replaced. Past that, the language is recorded as *not measurable* and is not redrawn. Do not avoid skipping to prevent an exclusion: a guess is worse than a skip.

## Using the tool

- **Left:** the clips, with ✓ for saved and · for not yet, and the language's progress as words labelled out of the total. You can stop and resume at any time. Each clip's unsaved work is kept in the browser as a draft, and a saved clip reopens with your times.
- **Top:** the waveform. **Below it:** the spectrogram, up to 8 kHz. **Bottom:** the reference words in order. The current word is orange. Click a word to make it current.
- **Mark the current word:** drag across it on the picture.
- **Move an edge:** drag an edge of the current word. Edges stop at the neighbouring words. Click inside another marked word to make it current.
- **Nudge by 5 ms:** <kbd>[</kbd> <kbd>]</kbd> move the start, <kbd>{</kbd> <kbd>}</kbd> move the end.
- **Play:** <kbd>Space</kbd> or a click on a marked word plays exactly its marks, after a quarter second of silence that lets headphones wake; <kbd>C</kbd> (or **context**) adds 150 ms before and after until the page is reloaded. A word not marked yet plays 3 s from where it can start. <kbd>P</kbd> or **▶ clip** plays the whole clip, <kbd>G</kbd> the gap before the word, <kbd>V</kbd> everything in view, <kbd>Esc</kbd> stops. Sound starts with your first click or key press on the page and stays on while it is open; the line under the words says `audio running` then. If it shows an error, say what it says. On an iPhone or iPad the silent switch does not mute it.
- **Scroll:** the wheel, a trackpad swipe, Shift+wheel, or the bar under the picture.
- **Zoom:** <kbd>+</kbd> <kbd>−</kbd>, Ctrl+wheel or a pinch. <kbd>F</kbd> fits the view to the word.
- **Other keys:** <kbd>S</kbd> skips the word (with the reason chosen beside it), <kbd>Backspace</kbd> clears it, <kbd>Ctrl+Z</kbd> undoes, <kbd>←</kbd> <kbd>→</kbd> go to the previous or next word.
- **Save:** <kbd>Ctrl+S</kbd> saves the clip. Every word must be marked or skipped first.
- **Pre-filled marks:** a clip you have not saved yet may open with marks from a forced aligner (MFA, committed as `testdata/speech-gate/seeds/<lang>/<clip>.json` with `source: "mfa-<version>/<model>-v<model version>"`). A line above the picture then says `pre-filled from …`. They are a guess: play and fix every word, mark the ones the aligner left out, then save. Your draft and your saved labels always win over a seed, and the saved label records the seed it started from (`seed`, or `null`).

The save is checked against the label schema: one entry per reference word, in order, with no overlap, inside the clip. A refused save says why.

## Where saves go, and handing back

Each clip's label is saved to `testdata/speech-gate/labels/<lang>/<clip>.json` in your checkout. `node scripts/speech-labels.mjs status --lang <lang>` shows what is left.

When a language, or all of them, is done:

1. Commit `testdata/speech-gate/labels/` (and any `clips.json` or `corpora.json` change from the Common Voice step) on a branch.
2. Push the branch to Gitea. 23b then runs `node scripts/speech-labels.mjs check` and writes `DATA_CARD.md`.

Do not edit a label by hand after it is saved; save it again through the tool.

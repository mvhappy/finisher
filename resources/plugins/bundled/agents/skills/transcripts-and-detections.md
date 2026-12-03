---
slug: transcripts-and-detections
title: Transcripts and detections
summary: What can stand in for transcripts and detections today, and how to find speech and pauses by ear and eye.
version: 1
---

## When to use it

When a request is about what is said ("the part where she mentions pricing") or what is seen
("every shot with the logo"), and you need to know where in the media it happens.

## What exists today

**Not available yet:** automatic transcription of an asset, word-level search over speech, and
shot, face or object detection. There is no command that returns them, so do not promise them.
Work with what the project already holds and with your own looking and listening.

What you can use instead:

- **Captions as a transcript.** If the project has caption tracks, `fin view --track t4` prints
  each caption's text with its time. Search those lines for the words you need; they are the
  closest thing to a transcript today. Captions may be edited or shortened, so confirm by
  listening before you cut on them.
- **Timed words from a file.** If the person gives you a word list (JSON objects of
  `{text, start, end}`) or an SRT file, `fin caption import --track t4 --words words.json --style st1` puts it
  on a caption track, after which the captions above apply.
- **Silences and loud moments.** `fin listen --from 1:00 --to 3:00` reports silences and the
  loudest moments per track. Sentences start after silences; reactions and laughter are often
  among the loudest moments.
- **Looking.** `fin media thumbs a7 --strip --tile-height 90` gives a filmstrip of a video
  asset; `fin look --at 12s,40s,75s` gives timeline frames. Scene changes show as jumps between
  neighbouring thumbnails.

## Worked example

Find where the speaker talks about pricing in a 20-minute interview that already has captions.

```
fin view --track t4 --range 0s..5:00 --budget 3000
fin view --track t4 --range 5:00..10:00 --budget 3000
fin view --track t4 --range 11:30..13:30 --detail --budget 800
fin listen --from 11:30 --to 13:30
fin look --at 11:42,12:55 --size 640x360
```

Page through the captions in windows: when a view runs over its budget, caption text is cut to
its first few words, so a long track read in one go hides the words you search for. Then narrow
to the lines mentioning prices. `fin listen`
gives the silences around the passage, so you can start on a clean breath and end after the
sentence lands.

## What to check after

- The words you found in captions are really in the audio at that time.
- The range starts and ends at silences, not mid-word.
- Anything you inferred (from loudness or thumbnails rather than words) is reported as an
  inference, so the person knows how sure you are.

## Usual mistakes

- Inventing transcript quotes. Only quote captions you read or words the person gave you.
- Treating caption timing as exact. Cue edges are often a few frames off the speech.
- Reading a whole long caption track with a large budget when a narrow range would do.
- Calling a loud moment a "highlight" without looking at what is happening in it.

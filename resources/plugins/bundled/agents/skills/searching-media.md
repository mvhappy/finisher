---
slug: searching-media
title: Searching media
summary: Finding source files by name, folder, kind and length, then looking at them before you trust a label.
version: 1
---

## When to use it

When a request names material that is not on the timeline yet ("the rooftop shots", "anything
from the second day"), or when you are a clip finder starting a search. Search wide first, then
narrow by looking.

## What exists today

- `fin asset ls`: what this project already holds (ids, kinds, paths, durations). Look here
  first; the material may already be in.
- `fin library ls`: the server's media libraries and their state.
- `fin search interview --kind video --min-duration 30s --limit 20`: names and folders across
  libraries, ranked. The same search is `fin library search`, with more filters (`--max-duration`,
  `--min-width`, `--min-height`, `--state`). Results page with `--cursor`.
- `fin library files raw day-2 --kind video`: one folder's subfolders and files, for browsing
  when names are unhelpful.
- `fin library show raw day-2/roof-03.mov`: one file with its probe (duration, size, rate).
- `fin asset add footage/roof-03.mov`: brings a file into the project as an asset. From an
  agent session the path must be inside the project folder or your session's workspace; any
  other path is refused (`PATH_NOT_ALLOWED`).
- `fin media thumbs a7 --at 5s,20s,40s` or `fin media thumbs a7 --strip --tile-height 90`:
  thumbnails or a filmstrip of a video asset already in the project, to see what is in it.

**Not available yet:** adding a library file that lies outside the project folder from an agent
session. Report its library path and probe facts, and the person adds it.

**Not available yet:** searching by what is seen or said inside the media (content, speech,
faces, objects). Search matches file names, folders and probe facts only, so a badly named file
is invisible to it; browse folders and look at thumbnails to cover that gap.

## Worked example

The person asks for wide shots of the city from the second shoot day.

```
fin asset ls --limit 50
fin search city --kind video --since 2026-10-02 --limit 20
fin library files raw day-2 --kind video
fin library show raw day-2/roof-03.mov
fin media thumbs a7 --at 2s,15s,30s
```

`--since` means changed since that date, not shot on it. Read the paths and ids from the
answers; the names above are examples. Files outside the project go into your report as
candidates; for assets already in the project, look at the thumbnails before deciding: a file
called `city-wide` may be a close-up, and an unnamed one may be exactly what was asked for.

## What to check after

- Each asset you added or proposed is one you looked at or probed, not one chosen by name alone.
- The probe facts fit the project (rate, resolution, orientation). A phone clip shot upright in
  a landscape project needs a decision, not a silent placement.
- You did not add the same file twice; `fin asset ls` shows paths.

## Usual mistakes

- Stopping at the first page of results. Rank is by name and folder match, not by fit.
- Trusting labels. Names are written once, in a hurry, by someone else.
- Adding many files "just in case". Every asset is something the person has to review.
- Searching only libraries when the project already holds the material.
- Forgetting that a library may still be scanning: `fin library status raw` says how far it is.

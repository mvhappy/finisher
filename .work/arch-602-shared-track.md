# arch-602-shared-track

Goal: a DecoderSession shares its VideoTrack (Arc) instead of copying it (#602).

Status: DecoderConfig::shared; FrameReader holds an Arc<VideoTrack> and opens through it; the
session clones the Arc (else copies, as before, for a plain DecoderConfig::new).

Next step: review, land.

Blockers/questions: Windows MF fallback inside a session not run here (macOS host).

Last verification: cargo test -p fin-codecs (20 suites ok); clippy fin-codecs, fin-workers clean.

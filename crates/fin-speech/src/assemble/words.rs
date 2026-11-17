//! The display words of a decoder's pieces (the module docs of [`super`] give the rule).

use fin_core::analysis::MAX_WORD_BYTES;

use super::AsrWord;
use crate::ctc::WordTime;

/// A decoder token's bytes, probability and (Parakeet) time, as [`asr_words`] reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct AsrPiece {
    pub bytes: Vec<u8>,
    pub prob: f64,
    pub time: Option<WordTime>,
}

/// One word being built: its bytes and the pieces that gave them.
#[derive(Default)]
struct Building {
    bytes: Vec<u8>,
    last_piece: Option<usize>,
    prob_sum: f64,
    pieces: u32,
    span: Option<WordTime>,
    untimed: bool,
}

impl Building {
    fn add(&mut self, i: usize, piece: &AsrPiece, byte: u8) {
        self.bytes.push(byte);
        if self.last_piece == Some(i) {
            return;
        }
        self.last_piece = Some(i);
        self.prob_sum += piece.prob;
        self.pieces += 1;
        match piece.time {
            None => self.untimed = true,
            Some(t) => {
                self.span = Some(match self.span {
                    None => t,
                    Some(s) => WordTime {
                        start_ms: s.start_ms.min(t.start_ms),
                        end_ms: s.end_ms.max(t.end_ms),
                    },
                });
            }
        }
    }

    fn finish(self, out: &mut Vec<AsrWord>) {
        if self.bytes.is_empty() {
            return;
        }
        let text = clean(&String::from_utf8_lossy(&self.bytes));
        if text.is_empty() {
            return;
        }
        out.push(AsrWord {
            text,
            conf: self.prob_sum / f64::from(self.pieces),
            time: if self.untimed { None } else { self.span },
        });
    }
}

/// C0 and C1 controls and the bidi marks, embeddings, overrides and isolates, and the line and
/// paragraph separators (as `Transcript::validate` refuses them).
fn forbidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{2028}'
                | '\u{2029}'
        )
}

/// The word without forbidden characters and surrounding whitespace, cut to
/// [`MAX_WORD_BYTES`] at a character boundary.
fn clean(s: &str) -> String {
    let kept: String = s.chars().filter(|&c| !forbidden(c)).collect();
    let mut out = String::new();
    for c in kept.trim().chars() {
        if out.len() + c.len_utf8() > MAX_WORD_BYTES {
            break;
        }
        out.push(c);
    }
    out.trim_end().to_string()
}

/// The display words of a chunk's pieces: the bytes joined and split at ASCII whitespace, each
/// word cleaned (control and bidi characters dropped, cut to 256 bytes, dropped if empty), its
/// `conf` the mean probability of the pieces that gave it bytes, and its time their span when
/// every one of them is timed, an end cut at the next timed word's start.
pub fn asr_words(pieces: &[AsrPiece]) -> Vec<AsrWord> {
    let mut out = Vec::new();
    let mut cur = Building::default();
    for (i, p) in pieces.iter().enumerate() {
        for &b in &p.bytes {
            if b.is_ascii_whitespace() || b == 0x0B {
                core::mem::take(&mut cur).finish(&mut out);
            } else {
                cur.add(i, p, b);
            }
        }
    }
    cur.finish(&mut out);
    for k in 1..out.len() {
        if let (Some(next), Some(prev)) = (out[k].time, out[k - 1].time.as_mut()) {
            prev.end_ms = prev.end_ms.min(next.start_ms).max(prev.start_ms);
        }
    }
    out
}

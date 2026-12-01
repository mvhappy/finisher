//! The platform-neutral chord grammar, reserved chords, and unbindable trust actions (first-class
//! spec §5.5, §5.16; plan 8K Task 5, Decided here #2).
//!
//! A chord is zero or more distinct modifiers from [`CHORD_MODIFIERS`] (`mod`, `shift`, `alt`;
//! `mod` is platform-neutral — `Cmd` on macOS, `Ctrl` on Linux/Windows) followed by a key from
//! [`CHORD_KEYS`], joined by `+`, all lowercase (e.g. `mod+shift+k`, `space`, `f5`). Canonical
//! modifier order is [`CHORD_MODIFIERS`]'s order so non-canonical spellings (`shift+mod+p`) cannot
//! bypass [`RESERVED_CHORDS`].
//!
//! [`RESERVED_CHORDS`] (panel focus escape, OS chords, security-relevant shell chords) cannot be
//! bound by plugins or keymaps — only `user` and `local` layers may rebind them. [`TRUST_ACTIONS`]
//! (actions of trust dialogs) are bindable by no layer at all. Both tables are seeded and `preview`
//! (fc §3.14, owner Q6).

use std::fmt;

/// The closed table of platform-neutral chord modifiers, in canonical order.
pub const CHORD_MODIFIERS: &[&str] = &["mod", "shift", "alt"];

/// The closed table of chord key names (lowercase ASCII).
pub const CHORD_KEYS: &[&str] = &[
    // Letters
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    // Digits
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    // Function keys
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    // Navigation and editing
    "escape",
    "enter",
    "tab",
    "space",
    "backspace",
    "delete",
    "insert",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    // Punctuation
    "minus",
    "equal",
    "bracketleft",
    "bracketright",
    "backslash",
    "semicolon",
    "quote",
    "backquote",
    "comma",
    "period",
    "slash",
];

/// The shell's escape chord that returns focus from a focused panel to the host (fc §5.16).
pub const PANEL_ESCAPE_CHORD: &str = "mod+escape";

/// Chords reserved by the host, OS, or security-relevant shell controls (fc §5.5, §5.16; seeded,
/// preview). Plugins and keymaps cannot bind these; only the `user` and `local` layers may.
/// Every entry is in canonical form.
pub const RESERVED_CHORDS: &[&str] = &[
    // Panel focus escape (fc §5.16).
    PANEL_ESCAPE_CHORD,
    // OS / window / app chords.
    "mod+q",
    "mod+w",
    "mod+h",
    "mod+m",
    "mod+comma",
    "mod+tab",
    "alt+f4",
    // Security-relevant shell controls (palette, reload, devtools).
    "mod+shift+p",
    "mod+shift+i",
    "mod+alt+i",
    "mod+r",
    "mod+shift+r",
    "f12",
];

/// Seeded shell actions of trust dialogs (fc §5.5, §5.1 U5; seeded, preview): bindable by no
/// layer. Sub-project 9 must put every trust-dialog action under the `trust.` namespace;
/// [`is_trust_action`] refuses the entire `trust` namespace (`trust` and `trust.*`),
/// case-sensitively as dotted action ids are parsed.
pub const TRUST_ACTIONS: &[&str] = &[
    "trust.approve",
    "trust.allow",
    "trust.deny",
    "trust.trust",
    "trust.install",
    "trust.permission.grant",
    "trust.project.trust",
    "trust.surface.edit",
    "trust.confirm",
    "trust.signin",
    "trust.pair",
];

/// Why a chord string failed [`Chord::parse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordError {
    Empty,
    EmptySegment,
    Whitespace,
    UnknownModifier(String),
    DuplicateModifier(&'static str),
    UnknownKey(String),
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChordError::Empty => f.write_str("chord is empty"),
            ChordError::EmptySegment => f.write_str("chord has an empty segment around `+`"),
            ChordError::Whitespace => f.write_str("chord must not contain whitespace"),
            ChordError::UnknownModifier(m) => {
                write!(
                    f,
                    "{m:?} is not a platform-neutral modifier (use mod, shift, alt)"
                )
            }
            ChordError::DuplicateModifier(m) => write!(f, "modifier {m:?} is repeated"),
            ChordError::UnknownKey(k) => write!(f, "{k:?} is not a key in the chord key table"),
        }
    }
}

/// A parsed, canonicalised platform-neutral chord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    /// Modifiers in [`CHORD_MODIFIERS`] order, each at most once.
    pub modifiers: Vec<&'static str>,
    /// Key from [`CHORD_KEYS`].
    pub key: &'static str,
}

impl Chord {
    /// Parses a chord string such as `"mod+shift+k"` or `"space"`.
    pub fn parse(s: &str) -> Result<Chord, ChordError> {
        if s.is_empty() {
            return Err(ChordError::Empty);
        }
        if s.chars().any(char::is_whitespace) {
            return Err(ChordError::Whitespace);
        }
        let parts: Vec<&str> = s.split('+').collect();
        if parts.iter().any(|p| p.is_empty()) {
            return Err(ChordError::EmptySegment);
        }
        let (&key_raw, mod_raws) = parts.split_last().expect("non-empty");
        let mut seen = [false; 3];
        for &m in mod_raws {
            let Some(idx) = CHORD_MODIFIERS.iter().position(|&known| known == m) else {
                return Err(ChordError::UnknownModifier(m.to_string()));
            };
            if seen[idx] {
                return Err(ChordError::DuplicateModifier(CHORD_MODIFIERS[idx]));
            }
            seen[idx] = true;
        }
        let Some(&key) = CHORD_KEYS.iter().find(|&&known| known == key_raw) else {
            return Err(ChordError::UnknownKey(key_raw.to_string()));
        };
        let modifiers = CHORD_MODIFIERS
            .iter()
            .enumerate()
            .filter_map(|(i, &m)| seen[i].then_some(m))
            .collect();
        Ok(Chord { modifiers, key })
    }

    /// Canonical string representation (`mod+shift+alt+<key>`).
    pub fn canonical(&self) -> String {
        if self.modifiers.is_empty() {
            return self.key.to_string();
        }
        let mut out = self.modifiers.join("+");
        out.push('+');
        out.push_str(self.key);
        out
    }
}

/// Whether `chord` (canonicalised) is in [`RESERVED_CHORDS`].
pub fn is_reserved(chord: &Chord) -> bool {
    let canon = chord.canonical();
    RESERVED_CHORDS.contains(&canon.as_str())
}

/// Whether `action` is an unbindable trust action: the whole `trust` namespace (`trust` or
/// `trust.*`), case-sensitively as dotted action ids are parsed. Sub-project 9 must place all
/// trust-dialog actions under `trust.`.
pub fn is_trust_action(action: &str) -> bool {
    action == "trust" || action.starts_with("trust.")
}

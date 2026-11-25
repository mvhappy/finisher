//! The real text put back where a plugin's op writes exactly the redacted text it read (#545 Q1,
//! owner decision 2026-11-24; design judge 2026-11-25), before fin-core applies the op, so the
//! transaction, journal, diff and inverse hold the real text.
//!
//! By position only: a value is restored when an op writes, at a text position
//! ([`super::model_text`]), exactly what the plugin read there (the pinned redacted project, not
//! one recomputed under the host's folders of the commit), and only the first time the
//! transaction writes that position (a `touched` set, as `moved` is for asset locations): after
//! it, the position holds what the transaction wrote. Nor where the transaction created the
//! entity (a literal id removed and added again names a new one). Never in an id, a kind name or a path.
//!
//! The ops restored: `param.set` (a graphic slot, a generator or effect param), `keyframe.set`
//! naming its key by id, `timeline.set`/`track.set` `name`, `marker.set` `label`, `style.set`
//! `name` and `text.family`, `caption.setStyle`'s overrides and `transition.set`'s params (each
//! map whole), and `caption.setText`: the words of the common prefix and suffix of the text and
//! the words the plugin read (a real word holding whitespace stays as read: the text would split
//! it). `caption.split`, `caption.merge` and `item.split` touch a caption's words. The creation
//! ops (`item.insert`, `effect.add`, `marker.add`, `track.add`, `timeline.add`, `bin.add`,
//! `style.add`) store what they are given: a copy of a redacted text stays redacted.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::model::{ParamValue, Project};
use crate::ops::Op;

use super::model_text::{Slot, TextAt, visit_text};

/// The redacted text positions of a pinned project, and what a transaction has written.
pub(super) struct Restore {
    /// Positions the plugin read redacted: what it read, and the real text.
    texts: HashMap<TextAt, (String, String)>,
    /// Captions whose words it read redacted, by item: the words it read, and the real ones.
    words: HashMap<String, (Vec<String>, Vec<String>)>,
    /// Positions the transaction has written (an empty key, override or param name: all of
    /// them).
    touched: HashSet<TextAt>,
    /// Entities this transaction created (an effect as `<item>/<fx>`): an id the plugin names
    /// again after removing and re-adding it is not what it read.
    created: HashSet<String>,
}

type Texts = (HashMap<TextAt, String>, HashMap<String, Vec<String>>);

fn texts_of(project: &Project) -> Texts {
    let mut p = project.clone();
    let (mut texts, mut words) = (HashMap::new(), HashMap::new());
    visit_text(&mut p, &mut |at, slot| match (at, slot) {
        (TextAt::Words(item), Slot::Words(w)) => {
            words.insert(item, w.iter().map(|w| w.text.clone()).collect());
        }
        (at, Slot::Text(s)) => {
            texts.insert(at, std::mem::take(s));
        }
        (_, Slot::Words(_)) => {}
    });
    (texts, words)
}

impl Restore {
    /// What a plugin that read `seen` (the redacted form of `real`) read redacted.
    pub(super) fn new(real: &Project, seen: &Project) -> Self {
        let (real_texts, mut real_words) = texts_of(real);
        let (seen_texts, seen_words) = texts_of(seen);
        let texts = seen_texts
            .into_iter()
            .filter_map(|(at, s)| match real_texts.get(&at) {
                Some(r) if *r != s => Some((at, (s, r.clone()))),
                _ => None,
            })
            .collect();
        let words = seen_words
            .into_iter()
            .filter_map(|(item, s)| match real_words.remove(&item) {
                Some(r) if r != s && r.len() == s.len() => Some((item, (s, r))),
                _ => None,
            })
            .collect();
        Restore {
            texts,
            words,
            touched: HashSet::new(),
            created: HashSet::new(),
        }
    }

    /// `op` with the real text where it writes back what the plugin read (see the module docs).
    pub(super) fn op(&mut self, op: &mut Op) {
        match op {
            Op::ParamSet(s) => {
                let at = TextAt::Param(s.item.clone(), s.path.clone());
                self.value(at, None, s.value.as_mut());
            }
            Op::KeyframeSet(k) => {
                let all = TextAt::Key(k.item.clone(), k.path.clone(), String::new());
                match &k.key {
                    Some(key) if !key.starts_with('$') => {
                        let at = TextAt::Key(k.item.clone(), k.path.clone(), key.clone());
                        self.value(at, Some(all), Some(&mut k.value));
                    }
                    // By time: which key it edits is not known here.
                    _ => {
                        self.touched.insert(all);
                    }
                }
            }
            Op::KeyframeRemove(k) => {
                self.touched
                    .insert(TextAt::Key(k.item.clone(), k.path.clone(), String::new()));
            }
            Op::TimelineSet(s) if s.path == "name" => {
                self.value(TextAt::Timeline(s.timeline.clone()), None, s.value.as_mut());
            }
            Op::TrackSet(s) if s.path == "name" => {
                self.value(TextAt::Track(s.track.clone()), None, s.value.as_mut());
            }
            Op::MarkerSet(s) if s.path == "label" => {
                self.value(TextAt::Marker(s.marker.clone()), None, s.value.as_mut());
            }
            Op::StyleSet(s) if matches!(s.path.as_str(), "name" | "text.family") => {
                let at = match s.path.as_str() {
                    "name" => TextAt::StyleName(s.style.clone()),
                    _ => TextAt::StyleFamily(s.style.clone()),
                };
                self.value(at, None, s.value.as_mut());
            }
            Op::CaptionSetStyle(s) => {
                if let Some(map) = &mut s.overrides {
                    let item = s.item.clone();
                    self.map(|k| TextAt::Override(item.clone(), k.into()), map);
                }
            }
            Op::TransitionSet(t) => {
                let id = t.id.clone();
                self.map(|k| TextAt::Transition(id.clone(), k.into()), &mut t.params);
            }
            Op::CaptionSetText(s) => self.caption(&s.item, &mut s.text),
            Op::CaptionSplit(s) => {
                self.touch_words(&s.item);
                self.created.insert(s.id.clone());
            }
            Op::ItemSplit(s) => {
                self.touch_words(&s.item);
                self.created.insert(s.id.clone());
            }
            Op::StyleAdd(a) => {
                self.created.insert(a.id.clone());
            }
            Op::MarkerAdd(a) => {
                self.created.insert(a.id.clone());
            }
            Op::TrackAdd(a) => {
                self.created.insert(a.id.clone());
            }
            Op::TimelineAdd(a) => {
                self.created.insert(a.id.clone());
            }
            Op::BinAdd(a) => {
                self.created.insert(a.id.clone());
            }
            Op::ItemInsert(a) => {
                self.created.insert(a.id.clone());
            }
            Op::EffectAdd(a) => {
                self.created.insert(format!("{}/{}", a.item, a.id));
            }
            Op::CaptionMerge(m) => {
                self.touch_words(&m.item);
                self.touch_words(&m.with);
            }
            _ => {}
        }
    }

    fn touch_words(&mut self, item: &str) {
        self.touched.insert(TextAt::Words(item.to_owned()));
    }

    /// A single value written at `at` (in `all`, when that stands for it too).
    fn value(&mut self, at: TextAt, all: Option<TextAt>, v: Option<&mut ParamValue>) {
        let fresh = all.is_none_or(|a| !self.touched.contains(&a));
        if self.touched.insert(at.clone())
            && fresh
            && let Some(ParamValue::Text(s)) = v
        {
            self.text(&at, s);
        }
    }

    /// A map written whole, its positions at `at(name)` (`at("")` stands for all of them).
    fn map(&mut self, at: impl Fn(&str) -> TextAt, map: &mut BTreeMap<String, ParamValue>) {
        if !self.touched.insert(at("")) {
            return;
        }
        for (k, v) in map {
            if let ParamValue::Text(s) = v {
                self.text(&at(k), s);
            }
        }
    }

    /// Whether this transaction created the entity holding `at`.
    fn created(&self, at: &TextAt) -> bool {
        let id = match at {
            TextAt::Project => return false,
            TextAt::Param(item, path) => {
                let fx = crate::params::effect_path(path).map(|(fx, _)| format!("{item}/{fx}"));
                if fx.is_some_and(|fx| self.created.contains(&fx)) {
                    return true;
                }
                item
            }
            TextAt::Timeline(id)
            | TextAt::Track(id)
            | TextAt::Marker(id)
            | TextAt::Bin(id)
            | TextAt::StyleName(id)
            | TextAt::StyleFamily(id)
            | TextAt::StyleOrigin(id)
            | TextAt::StyleZone(id)
            | TextAt::Override(id, _)
            | TextAt::Key(id, _, _)
            | TextAt::Transition(id, _)
            | TextAt::Words(id) => id,
        };
        self.created.contains(id)
    }

    fn text(&self, at: &TextAt, s: &mut String) {
        if let Some((seen, real)) = self.texts.get(at)
            && !self.created(at)
            && s == seen
        {
            s.clone_from(real);
        }
    }

    /// `caption.setText`: the words of the common prefix and suffix of `text` and the words the
    /// plugin read, real again.
    fn caption(&mut self, item: &str, text: &mut String) {
        if !self.touched.insert(TextAt::Words(item.to_owned())) {
            return;
        }
        let Some((seen, real)) = self.words.get(item) else {
            return;
        };
        if self.created.contains(item) {
            return;
        }
        let typed: Vec<&str> = text.split_whitespace().collect();
        let pre = typed
            .iter()
            .zip(seen)
            .take_while(|(t, s)| **t == *s)
            .count();
        let room = typed.len().min(seen.len()) - pre;
        let suf = typed
            .iter()
            .rev()
            .zip(seen.iter().rev())
            .take(room)
            .take_while(|(t, s)| **t == **s)
            .count();
        let mut out = typed.clone();
        let (n, m) = (typed.len(), seen.len());
        let pairs = (0..pre)
            .map(|i| (i, i))
            .chain((1..=suf).map(|j| (n - j, m - j)));
        for (o, s) in pairs {
            let r = real[s].as_str();
            if !r.is_empty() && !r.contains(char::is_whitespace) {
                out[o] = r;
            }
        }
        if out != typed {
            *text = out.join(" ");
        }
    }
}

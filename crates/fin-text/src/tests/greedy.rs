//! The line breaker is the 4C greedy loop, exactly (spec 4C, line breaking: a line grows one
//! word at a time while its aligned ink reaches out no further than its first word's). A
//! faster breaker must give the same layout and glyphs for every request: [`reference`] is a
//! verbatim copy of the 4C loop, driven through the same pass.

use std::sync::Arc;

use fin_core::layout::{Align, FaceRef, TextRequest, TextStyle};
use fin_testfonts as tf;
use sha2::{Digest, Sha256};

use crate::measure::{Line, Pass, Shaper, excess, pass, pass_by};
use crate::system::{self, Key, System};

/// The 4C breaker (fin-text revision 3), copied verbatim.
fn reference(sh: &Shaper, sys: &mut System, first: usize) -> Line {
    let n = sh.req.words.len();
    if sh.max.is_none() {
        return sh.shape(sys, first..n);
    }
    let mut best = sh.shape(sys, first..first + 1);
    let allowed = excess(&best, sh.max);
    for end in first + 2..=n {
        let candidate = sh.shape(sys, first..end);
        if excess(&candidate, sh.max) > allowed {
            break;
        }
        best = candidate;
    }
    best
}

struct Font {
    name: &'static str,
    sha: String,
    bytes: Arc<[u8]>,
    /// The characters words are drawn from (its own and, for a fallback list, the others').
    chars: Vec<char>,
}

fn font(name: &'static str, bytes: Vec<u8>, chars: &str) -> Font {
    let sha = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Font {
        name,
        sha,
        bytes: bytes.into(),
        chars: chars.chars().filter(|c| *c != ' ').collect(),
    }
}

fn fonts() -> Vec<Font> {
    vec![
        font("sans", tf::test_sans(), "abcdefgWMil.,!?'-АБВабвёЁ"),
        font("overhang", tf::test_overhang(), "WJa\u{301}\u{5d0}\u{5b8}"),
        font("rtl", tf::test_rtl(), "אבגדהוזחטי0123.,"),
        font("han", tf::test_han(), "一人中日大子的国文字abc"),
        font("kern", tf::test_kerned(), "AVTaoyWw.,"),
        font("arabic", tf::test_arabic(), "ابتثجحخدذر0123"),
        font("color", tf::test_color(), "abc\u{1F600}"),
    ]
}

fn system(faces: &[&Font], weight: u16) -> System {
    let key = Key {
        faces: faces.iter().map(|f| (f.sha.clone(), 0)).collect(),
        weight,
    };
    system::build(&key, faces.iter().map(|f| f.bytes.clone()).collect()).unwrap()
}

fn request(faces: &[&Font], words: Vec<String>, style: TextStyle, max: Option<f64>) -> TextRequest {
    TextRequest {
        words,
        style,
        faces: faces
            .iter()
            .map(|f| FaceRef {
                sha256: f.sha.clone(),
                face: 0,
                family: f.name.into(),
                weight: 400,
                italic: false,
            })
            .collect(),
        max_width: max,
        max_lines: None,
    }
}

fn style(size: f64, spacing: f64, align: Align) -> TextStyle {
    TextStyle {
        family: "Test".into(),
        weight: 400,
        italic: false,
        size,
        line_height: 1.0,
        letter_spacing: spacing,
        align,
    }
}

/// The pass and the reference pass, layout and glyphs, side by side.
fn both(sys: &mut System, req: &TextRequest) -> (Pass, Pass) {
    let new = pass(sys, req, true);
    let old = pass_by(sys, req, true, reference);
    (new, old)
}

fn assert_same(new: &Pass, old: &Pass, what: &str) {
    assert_eq!(new.layout, old.layout, "{what}: layout");
    assert_eq!(new.glyphs, old.glyphs, "{what}: glyphs");
}

#[test]
fn a_line_that_fits_again_after_it_stopped_fitting_breaks_where_it_stopped() {
    // Right-aligned `TestOverhang`: 16 `a`s fit (ink 19,950 of 20,000 units), with `W` they
    // do not (20,550: W's ink overhangs its advance), with the next `a` they fit again
    // (19,950). The greedy loop ends the first line at 16 words.
    let all = fonts();
    let overhang = &all[1];
    let mut sys = system(&[overhang], 400);
    let mut words = vec!["a".to_string(); 16];
    words.extend(["W".to_string(), "a".to_string()]);
    let req = request(
        &[overhang],
        words,
        style(1000.0, 0.0, Align::Right),
        Some(20_000.0),
    );
    let (new, old) = both(&mut sys, &req);
    let ends: Vec<u32> = old.layout.lines.iter().map(|l| l.end_word).collect();
    assert_eq!(ends, [16, 18], "the reference breaks after the 16th word");
    assert_same(&new, &old, "overhang, right-aligned");
}

/// xorshift64*: a fixed sequence, the same on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

#[test]
fn the_breaker_is_the_greedy_loop_on_random_requests() {
    let all = fonts();
    let f = |name: &str| all.iter().find(|x| x.name == name).unwrap();
    // Face lists: a primary alone, and fallback lists mixing scripts and directions.
    let lists: Vec<Vec<&Font>> = vec![
        vec![f("sans")],
        vec![f("overhang")],
        vec![f("kern")],
        vec![f("sans"), f("rtl")],
        vec![f("rtl"), f("sans")],
        vec![f("arabic"), f("sans")],
        vec![f("sans"), f("han"), f("color")],
        vec![f("overhang"), f("rtl")],
    ];
    let mut systems: Vec<System> = lists.iter().map(|l| system(l, 400)).collect();
    let aligns = [Align::Left, Align::Center, Align::Right];
    let spacings = [0.0, 0.0, 0.05, -0.1, -0.5, 0.5, 2.0];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for case in 0..400 {
        let k = rng.below(lists.len());
        let chars: Vec<char> = lists[k].iter().flat_map(|f| f.chars.clone()).collect();
        let n = 1 + rng.below(40);
        let words: Vec<String> = (0..n)
            .map(|_| (0..1 + rng.below(4)).map(|_| *rng.pick(&chars)).collect())
            .collect();
        let size = *rng.pick(&[12.0, 50.0, 100.0, 1000.0]);
        let st = style(size, *rng.pick(&spacings), *rng.pick(&aligns));
        // From a few words a line to dozens.
        let max = Some(size * (1.0 + rng.below(30) as f64));
        let req = request(&lists[k], words, st, max);
        let (new, old) = both(&mut systems[k], &req);
        assert_same(&new, &old, &format!("case {case}: {req:?}"));
    }
}

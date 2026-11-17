//! The memo's charge (audit RENDER-4 review S1): what an entry keeps alive, counted
//! conservatively, so a request of many empty words is not free.

use fin_core::layout::{Align, TextLayout, TextRequest, TextStyle, WordBox};

use crate::MEMO_BYTES;
use crate::memo::{Memo, charge, hash};
use crate::shape::{Glyph, ShapedText, ShapedWord};

fn req(words: Vec<String>) -> TextRequest {
    TextRequest {
        words,
        style: TextStyle {
            family: "Test".into(),
            weight: 400,
            italic: false,
            size: 10.0,
            line_height: 1.0,
            letter_spacing: 0.0,
            align: Align::Left,
        },
        faces: Vec::new(),
        max_width: None,
        max_lines: None,
    }
}

fn layout(n: usize) -> TextLayout {
    TextLayout {
        lines: Vec::new(),
        words: vec![
            WordBox {
                line: 0,
                x: 0,
                width: 0
            };
            n
        ],
        width: 0,
        height: 0,
        overflow: false,
        missing: Vec::new(),
        faces: Vec::new(),
    }
}

fn shaped(n: usize, glyphs: usize) -> ShapedText {
    let g = Glyph {
        font: "f".repeat(64),
        face: 0,
        id: 1,
        x: 0.0,
        y: 0.0,
        size: 10.0,
        weight: 400,
    };
    ShapedText {
        words: (0..n)
            .map(|_| ShapedWord {
                glyphs: vec![g.clone(); glyphs],
                word_box: WordBox {
                    line: 0,
                    x: 0,
                    width: 0,
                },
            })
            .collect(),
    }
}

#[test]
fn empty_words_are_charged() {
    let r = req(vec![String::new(); 1_000_000]);
    let c = charge(&r, &layout(1_000_000), None);
    // At least a `String` and a `WordBox` a word.
    assert!(c >= 1_000_000 * (24 + 12), "{c}");
    assert!(c > MEMO_BYTES);
}

#[test]
fn glyphs_are_charged_when_kept() {
    let r = req(vec!["ab".into(); 10]);
    let l = layout(10);
    let without = charge(&r, &l, None);
    let with = charge(&r, &l, Some(&shaped(10, 2)));
    // Each glyph keeps its own font string (64 bytes) beside its fields.
    assert!(
        with >= without + 20 * (64 + std::mem::size_of::<Glyph>()),
        "{without} -> {with}"
    );
}

#[test]
fn an_upgrade_to_glyphs_is_charged_and_evicts() {
    // Two entries that fit as layouts; adding glyphs to one passes the budget, so the least
    // recently used one goes.
    let words = MEMO_BYTES / 90;
    let a = req(vec![String::new(); words]);
    let mut b = a.clone();
    b.style.size = 11.0;
    let (la, lb) = (
        charge(&a, &layout(words), None),
        charge(&b, &layout(words), None),
    );
    let sb = charge(&b, &layout(words), Some(&shaped(words, 0)));
    assert!(la + lb <= MEMO_BYTES && sb <= MEMO_BYTES && la + sb > MEMO_BYTES);
    let mut memo = Memo::default();
    memo.put(hash(&a), &a, layout(words), None);
    memo.put(hash(&b), &b, layout(words), None);
    assert!(memo.layout(hash(&a), &a).is_some() && memo.layout(hash(&b), &b).is_some());
    assert_eq!(memo.charged(), la + lb);
    memo.put(hash(&b), &b, layout(words), Some(shaped(words, 0)));
    assert!(memo.shaped(hash(&b), &b).is_some());
    assert!(
        memo.layout(hash(&a), &a).is_none(),
        "the older entry is evicted"
    );
    assert_eq!(memo.charged(), sb);
}

#[test]
fn an_upgrade_past_the_budget_keeps_the_layout_only() {
    let words = MEMO_BYTES / 90;
    let a = req(vec![String::new(); words]);
    let mut memo = Memo::default();
    memo.put(hash(&a), &a, layout(words), None);
    let huge = shaped(words, 8);
    assert!(charge(&a, &layout(words), Some(&huge)) > MEMO_BYTES);
    memo.put(hash(&a), &a, layout(words), Some(huge));
    assert!(memo.layout(hash(&a), &a).is_some());
    assert!(memo.shaped(hash(&a), &a).is_none());
    assert_eq!(memo.charged(), charge(&a, &layout(words), None));
}

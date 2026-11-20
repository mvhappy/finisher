//! whisper greedy decoding (plan 8C Task 10) over scripted decoders and a small byte-level
//! vocabulary built here: the forced prompt, the suppressed tokens, the stops and the UTF-8
//! detokenisation across tokens.

use fin_core::CoreError;
use fin_speech::verbalise::Lang;
use fin_speech::whisper::{self, Decoded, MAX_TOKENS, Stop, Vocab};

/// GPT-2's byte-to-character table, written out from its definition: the printable bytes
/// `!`–`~`, `¡`–`¬`, `®`–`ÿ` stand for themselves, the other 68 bytes for U+0100 on, in order.
fn byte_char(b: u8) -> char {
    let printable = |b: u8| matches!(b, 0x21..=0x7E | 0xA1..=0xAC | 0xAE..=0xFF);
    if printable(b) {
        return char::from(b);
    }
    let n = (0..b).filter(|&x| !printable(x)).count() as u32;
    char::from_u32(256 + n).unwrap()
}

fn level(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| byte_char(b)).collect()
}

const MERGED: [&[u8]; 8] = [
    b" the",       // 256
    &[0x20, 0xD0], // 257 " " + the first byte of п
    &[0xBF, 0xD1], // 258 the second byte of п, the first of р
    &[0xD0, 0xB8], // 259 и
    b" a",         // 260
    b" b",         // 261
    b" c",         // 262
    b"<|",         // 263 a normal token that looks like a special one
];
const SPECIALS: [&str; 16] = [
    "<|endoftext|>",         // 264
    "<|startoftranscript|>", // 265
    "<|en|>",                // 266
    "<|de|>",                // 267
    "<|es|>",                // 268
    "<|fr|>",                // 269
    "<|pt|>",                // 270
    "<|uk|>",                // 271
    "<|translate|>",         // 272
    "<|transcribe|>",        // 273
    "<|startoflm|>",         // 274
    "<|startofprev|>",       // 275
    "<|nospeech|>",          // 276
    "<|notimestamps|>",      // 277
    "<|0.00|>",              // 278
    "<|0.02|>",              // 279
];
const THE: u32 = 256;
const EOT: u32 = 264;
const SOT: u32 = 265;
const SPACE: u32 = 0x20;
const N: usize = 280;

fn normal() -> Vec<String> {
    (0..=255u8)
        .map(|b| level(&[b]))
        .chain(MERGED.iter().map(|m| level(m)))
        .collect()
}

fn vocab() -> Vocab {
    Vocab::new(&normal(), &SPECIALS).expect("vocab")
}

/// Logits that rank `ids` first, second … (5.0, 4.9 …) over a floor of 0.
fn ranked(ids: &[u32]) -> Vec<f32> {
    let mut v = vec![0.0f32; N];
    for (k, &id) in ids.iter().enumerate() {
        v[id as usize] = 5.0 - 0.1 * k as f32;
    }
    v
}

fn stage(e: &CoreError) -> &str {
    e.details["stage"].as_str().unwrap_or("")
}

fn ids(d: &Decoded) -> Vec<u32> {
    d.tokens.iter().map(|t| t.id).collect()
}

#[test]
fn whisper_forced_language_prompt() {
    let v = vocab();
    assert_eq!((v.len(), v.eot()), (N, EOT));
    assert_eq!(v.prompt(Lang::Uk).unwrap(), vec![SOT, 271, 273, 277]);
    assert_eq!(v.prompt(Lang::Pt).unwrap(), vec![SOT, 270, 273, 277]);
    assert_eq!(v.prompt(Lang::En).unwrap(), vec![SOT, 266, 273, 277]);
    assert_eq!(v.language_token("de"), Some(267));
    assert_eq!(v.language_token("ja"), None);

    // The decoder sees the prompt, then the prompt and each decoded token. At the first step
    // the timestamp, the language token, `<|endoftext|>` and the bare space rank above ` the`
    // and are all suppressed; at the second `<|endoftext|>` ends it.
    let prompt = v.prompt(Lang::Uk).unwrap();
    let mut seen: Vec<Vec<u32>> = Vec::new();
    let mut decoder = |tokens: &[u32]| -> Result<Vec<f32>, CoreError> {
        seen.push(tokens.to_vec());
        Ok(match seen.len() {
            1 => ranked(&[278, 266, EOT, SPACE, 263, THE]),
            _ => ranked(&[EOT, THE]),
        })
    };
    let got = whisper::greedy(&v, &prompt, &mut decoder).unwrap();
    assert_eq!(ids(&got), vec![263]);
    assert_eq!(got.stop, Stop::EndOfText);
    assert_eq!(
        seen,
        vec![prompt.clone(), [prompt.as_slice(), &[263]].concat()]
    );
    assert!(got.tokens[0].prob > 0.0 && got.tokens[0].prob < 1.0);
    assert_eq!(
        whisper::words(&v, &got)
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>(),
        vec!["<|"],
        "a normal token is text, whatever it looks like"
    );

    // A vocabulary without a language's token cannot force it; one without the task tokens or
    // with a token that is not a byte-level string is refused.
    let no_fr: Vec<&str> = SPECIALS
        .iter()
        .copied()
        .filter(|s| *s != "<|fr|>")
        .collect();
    let v2 = Vocab::new(&normal(), &no_fr).unwrap();
    assert_eq!(stage(&v2.prompt(Lang::Fr).unwrap_err()), "asr");
    let no_task: Vec<&str> = SPECIALS
        .iter()
        .copied()
        .filter(|s| *s != "<|transcribe|>")
        .collect();
    assert_eq!(stage(&Vocab::new(&normal(), &no_task).unwrap_err()), "asr");
    let mut bad = normal();
    bad[40] = "€".into();
    assert_eq!(stage(&Vocab::new(&bad, &SPECIALS).unwrap_err()), "asr");

    // Language detection reads the language tokens after the start token alone.
    let mut detect = |tokens: &[u32]| -> Result<Vec<f32>, CoreError> {
        assert_eq!(tokens, [SOT]);
        Ok(ranked(&[THE, 267, 271]))
    };
    assert_eq!(whisper::detect_language(&v, &mut detect).unwrap(), "de");

    // A logit count other than the vocabulary's, or a NaN, is refused.
    let mut short = |_: &[u32]| Ok(vec![0.0f32; N - 1]);
    assert_eq!(
        stage(&whisper::greedy(&v, &prompt, &mut short).unwrap_err()),
        "asr"
    );
    let mut nan = |_: &[u32]| {
        let mut l = ranked(&[THE]);
        l[3] = f32::NAN;
        Ok(l)
    };
    assert_eq!(
        stage(&whisper::greedy(&v, &prompt, &mut nan).unwrap_err()),
        "asr"
    );
    // So is an infinite logit, either sign.
    for inf in [f32::INFINITY, f32::NEG_INFINITY] {
        let mut infinite = |_: &[u32]| {
            let mut l = ranked(&[THE]);
            l[3] = inf;
            Ok(l)
        };
        let e = whisper::greedy(&v, &prompt, &mut infinite).unwrap_err();
        assert_eq!(
            (e.code.as_str(), stage(&e)),
            ("ANALYSIS_FAILED", "asr"),
            "{inf}"
        );
    }
}

/// A decoder that answers `script(step)` as the top token.
fn scripted(script: impl Fn(usize) -> u32) -> impl FnMut(&[u32]) -> Result<Vec<f32>, CoreError> {
    let mut step = 0usize;
    move |_: &[u32]| {
        let id = script(step);
        step += 1;
        Ok(ranked(&[id]))
    }
}

#[test]
fn whisper_repetition_stops() {
    let v = vocab();
    let prompt = v.prompt(Lang::En).unwrap();
    let (a, b, c) = (260u32, 261u32, 262u32);

    // One token forever: 16 copies stop it, and one is kept.
    let got = whisper::greedy(&v, &prompt, &mut scripted(|_| THE)).unwrap();
    assert_eq!((ids(&got), got.stop), (vec![THE], Stop::Repetition));

    // A block of three after a word: 6 copies (⌈16 / 3⌉) stop it, the word and one copy kept.
    let block = [a, b, c];
    let got = whisper::greedy(
        &v,
        &prompt,
        &mut scripted(|s| if s == 0 { THE } else { block[(s - 1) % 3] }),
    )
    .unwrap();
    assert_eq!(
        (ids(&got), got.stop),
        (vec![THE, a, b, c], Stop::Repetition)
    );

    // A block of four: 4 copies.
    let block = [a, b, c, THE];
    let mut calls = 0;
    let got = whisper::greedy(&v, &prompt, &mut |t: &[u32]| {
        calls += 1;
        Ok(ranked(&[block[(t.len() - prompt.len()) % 4]]))
    })
    .unwrap();
    assert_eq!((ids(&got), got.stop), (block.to_vec(), Stop::Repetition));
    assert_eq!(calls, 16);

    // 15 of one token and the end: below the bound, all kept.
    let got = whisper::greedy(
        &v,
        &prompt,
        &mut scripted(|s| if s < 15 { THE } else { EOT }),
    )
    .unwrap();
    assert_eq!((got.tokens.len(), got.stop), (15, Stop::EndOfText));

    // No short period (40 distinct tokens in turn): the 224-token cap.
    assert_eq!(MAX_TOKENS, 224);
    let got = whisper::greedy(&v, &prompt, &mut scripted(|s| 0x41 + (s % 40) as u32)).unwrap();
    assert_eq!((got.tokens.len(), got.stop), (MAX_TOKENS, Stop::Cap));
}

#[test]
fn whisper_bytes_detokenise_utf8_across_tokens() {
    let v = vocab();
    // Every single-byte token is its byte.
    for b in 0..=255u8 {
        assert_eq!(v.decode(&[u32::from(b)]), vec![b], "byte {b:#04x}");
    }
    // " при": п is split over tokens 257 and 258, р over 258 and the single-byte 0x80 token.
    let tokens = [257, 258, 0x80, 259];
    assert_eq!(v.decode(&tokens), " при".as_bytes());
    assert_eq!(
        v.decode(&[EOT, SOT, 271]),
        Vec::<u8>::new(),
        "specials give no bytes"
    );
    let prompt = v.prompt(Lang::Uk).unwrap();
    let mut step = 0;
    let mut decoder = |_: &[u32]| {
        let id = tokens.get(step).copied().unwrap_or(EOT);
        step += 1;
        Ok(ranked(&[id]))
    };
    let got = whisper::greedy(&v, &prompt, &mut decoder).unwrap();
    assert_eq!(ids(&got), tokens.to_vec());
    let words = whisper::words(&v, &got);
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].text, "при");
    assert_eq!(words[0].time, None, "whisper is decoded without timestamps");
    let mean = got.tokens.iter().map(|t| t.prob).sum::<f64>() / 4.0;
    assert!((words[0].conf - mean).abs() < 1e-12);

    // Words split at ASCII whitespace; a byte sequence cut short decodes as U+FFFD.
    let d = Decoded {
        tokens: [THE, 260, 0x0A, 261, 257]
            .iter()
            .map(|&id| whisper::WhisperToken { id, prob: 1.0 })
            .collect(),
        stop: Stop::Cap,
    };
    let texts: Vec<String> = whisper::words(&v, &d).into_iter().map(|w| w.text).collect();
    assert_eq!(texts, vec!["the", "a", "b", "\u{FFFD}"]);
}

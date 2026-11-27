//! The browser's Lottie frame, slots and texts (6F Task 17, Decision 19): `fin-wasm` computes
//! what dotlottie-web draws (the frame, the raster size, the template it loads with its text
//! slots drawn by `fin-captions`, and the slot document it applies) with the code the look's
//! worker runs (`fin-graphics`' pure `lottie-plan`, `fin_media::graphic_time`).
#![cfg(feature = "main")]

use fin_core::Rational;
use fin_graphics::lottie;
use fin_wasm::core::lottie_frame;

/// A small deterministic generator (no `rand` in the tree).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 11
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// The frame by another method than `graphic_time`'s: among the integers next to the float
/// estimate, the one nearest `t × r` by exact `i128` comparison, ties to even, then clamped.
fn oracle(t: Rational, r: Rational, ip: i64, op: i64) -> i64 {
    let (num, den) = (
        i128::from(t.num()) * i128::from(r.num()),
        i128::from(t.den()) * i128::from(r.den()),
    );
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let guess = (num as f64 / den as f64).round() as i128;
    // |num/den − n| as the numerator over `den` (×2 to keep halves exact).
    let dist = |n: i128| (2 * num - 2 * n * den).abs();
    let best = (guess - 2..=guess + 2)
        .min_by(|&a, &b| dist(a).cmp(&dist(b)).then((a & 1).cmp(&(b & 1))))
        .expect("five candidates");
    let last = op.saturating_sub(1).max(ip);
    (i128::from(ip) + best).clamp(i128::from(ip), i128::from(last)) as i64
}

#[test]
fn lottie_frame_rule_one_definition() {
    let rates = [
        Rational::from_int(30),
        Rational::from_int(24),
        Rational::from_int(60),
        Rational::new(30_000, 1001).unwrap(),
        Rational::new(24_000, 1001).unwrap(),
        Rational::new(25_123, 1000).unwrap(),
    ];
    let mut g = Lcg(0x6f17);
    let (mut ties, mut low, mut high) = (0, 0, 0);
    for i in 0..1000 {
        let rate = rates[i % rates.len()];
        let total = 1 + g.below(300) as u32;
        let op = i64::from(total);
        // Every fourth time is an exact tie (k + ½ frames); the rest are random rationals,
        // some before the start and some past the end.
        let time = if i % 4 == 0 {
            let k = g.below(u64::from(total) + 4) as i64 - 2;
            // (2k + 1) / (2 × rate) seconds is k + ½ frames.
            Rational::new((2 * k + 1) * rate.den(), 2 * rate.num()).unwrap()
        } else {
            let den = 1 + g.below(100_000) as i64;
            let span = (op + 20) * den / 10;
            Rational::new(g.below(span as u64 * 2) as i64 - span / 4, den).unwrap()
        };
        let wasm = lottie_frame::frame(time, rate, total as f32);
        // The look's worker: `lottie::frame_index(g.time, rate, 0, info.count())`.
        let native = lottie::frame_index(
            time,
            rate,
            0,
            i64::from(lottie::plan::frame_count(total as f32)),
        );
        assert_eq!(
            i64::from(wasm),
            native,
            "time {time:?} rate {rate:?} total {total}"
        );
        assert_eq!(
            native,
            oracle(time, rate, 0, op),
            "time {time:?} rate {rate:?} total {total}"
        );
        let exact = time.num() as f64 * rate.num() as f64 / (time.den() as f64 * rate.den() as f64);
        ties += usize::from(i % 4 == 0 && (0.0..op as f64 - 1.0).contains(&exact));
        low += usize::from(exact < 0.0);
        high += usize::from(exact > op as f64 - 1.0);
    }
    // The run did reach ties inside the template and both clamps.
    assert!(
        ties > 100 && low > 20 && high > 20,
        "ties {ties}, below {low}, past {high}"
    );
    // A tie goes to the even frame (½ → 0, 1½ → 2, 2½ → 2) on both sides.
    let r = Rational::from_int(30);
    for (n, want) in [(1, 0), (3, 2), (5, 2), (7, 4)] {
        let t = Rational::new(n, 60).unwrap();
        assert_eq!(lottie_frame::frame(t, r, 90.0), want);
    }
    // A fractional count: thorvg's 89.5 frames give 90 to draw from.
    assert_eq!(lottie_frame::frame(Rational::from_int(10), r, 89.5), 89);
    // The template rate is the probe's.
    for fr in [30.0, 29.97, 23.976, 59.94, 25.123, 12.5, 0.0, -1.0, 1000.5] {
        assert_eq!(
            lottie_frame::rate(fr),
            fin_probe::lottie::rate(fr),
            "fr {fr}"
        );
    }
}

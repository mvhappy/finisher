//! The audio comparison behind `unchangedExcept`'s `range`: is the main timeline's audio outside
//! the range what it was after setup?
//!
//! Both snapshots' audio plans (`fin_core::eval::eval_audio`) over the whole timeline are cut
//! into **atoms**: stretches of one sounding item outside the range, with what plays (track,
//! asset, source time, speed) and how (gain, its fades and crossfade sides, pan). Each curve is
//! put in a form that does not depend on where a piece was cut (hold, flat and linear curves as a
//! value and a slope; an eased curve as its end values and its progress and rate), and touching
//! atoms that continue each other are merged, so a split that changes nothing outside the range
//! is no difference. Then the two lists must match, value for value within [`EPS`]. Effects are
//! not compared here (`effect` is its own kind of change). An eased gain curve re-cut by a split
//! may differ in form though not in sound; such a split outside the range shows as a difference.
//! A plan's segments are whole pieces and may reach past their item's span (audit RENDER-9);
//! atoms are cut only within the span, each read from the piece that holds it.

use fin_core::eval::{AudioItem, CurveTerm, ShapeKind, eval_audio};
use fin_core::{Curve, Interp, Project, Rational};

use super::{core, fmt_range, fmt_s};
use crate::words::timeline_end;

/// How close two levels (dB, pan, progress) must be to count as equal.
const EPS: f64 = 1e-6;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= EPS
}

/// An eased curve from an atom's start: `lerp(v0, v1, ease(u0 + du·(t − start)))`.
#[derive(Debug, Clone, PartialEq)]
struct Eased {
    v: [f64; 2],
    interp: Interp,
    u0: f64,
    du: f64,
}

/// A sum of curves from an atom's start: `at + slope·(t − start)` plus the eased terms.
#[derive(Debug, Clone, Default, PartialEq)]
struct Sum {
    at: f64,
    slope: f64,
    eased: Vec<Eased>,
}

impl Sum {
    /// Adds the curve `(v, interp, u)` of a segment over `[from, to)`, read from `x`.
    fn add(&mut self, v: [f64; 2], interp: &Interp, u: [f64; 2], span: [Rational; 3]) {
        let [from, to, x] = span;
        let len = to.to_f64() - from.to_f64();
        let du = if len > 0.0 { (u[1] - u[0]) / len } else { 0.0 };
        let ux = u[0] + du * (x.to_f64() - from.to_f64());
        match *interp {
            Interp::Hold => self.at += v[0],
            _ if v[0] == v[1] => self.at += v[0],
            Interp::Linear => {
                self.at += v[0] + (v[1] - v[0]) * ux;
                self.slope += (v[1] - v[0]) * du;
            }
            Interp::Bezier { .. } => self.eased.push(Eased {
                v,
                interp: *interp,
                u0: ux,
                du,
            }),
        }
    }

    fn add_terms(&mut self, terms: &[CurveTerm], span: [Rational; 3]) {
        for t in terms {
            self.add(t.v, &t.interp, t.u, span);
        }
    }

    /// The same curves read `dt` seconds later.
    fn shifted(&self, dt: f64) -> Sum {
        Sum {
            at: self.at + self.slope * dt,
            slope: self.slope,
            eased: self
                .eased
                .iter()
                .map(|e| Eased {
                    u0: e.u0 + e.du * dt,
                    ..e.clone()
                })
                .collect(),
        }
    }

    fn same(&self, o: &Sum) -> bool {
        near(self.at, o.at)
            && near(self.slope, o.slope)
            && self.eased.len() == o.eased.len()
            && self.eased.iter().zip(&o.eased).all(|(a, b)| {
                a.interp == b.interp
                    && near(a.v[0], b.v[0])
                    && near(a.v[1], b.v[1])
                    && near(a.u0, b.u0)
                    && near(a.du, b.du)
            })
    }
}

/// A fade or crossfade side from an atom's start: progress `p0 + dp·(t − start)`.
#[derive(Debug, Clone, PartialEq)]
struct Side {
    kind: ShapeKind,
    curve: Curve,
    p0: f64,
    dp: f64,
}

/// One stretch of one sounding item outside the range.
#[derive(Debug, Clone)]
struct Atom {
    track: String,
    asset: String,
    speed: Rational,
    from: Rational,
    to: Rational,
    /// Source time at `from`.
    source: Rational,
    gain: Option<(Sum, Vec<Side>)>,
    pan: Option<Sum>,
}

impl Atom {
    /// The curves read `dt` seconds later.
    fn curves_at(&self, dt: f64) -> (Option<(Sum, Vec<Side>)>, Option<Sum>) {
        let gain = self.gain.as_ref().map(|(g, sides)| {
            let sides = sides
                .iter()
                .map(|s| Side {
                    p0: s.p0 + s.dp * dt,
                    ..s.clone()
                })
                .collect();
            (g.shifted(dt), sides)
        });
        (gain, self.pan.as_ref().map(|p| p.shifted(dt)))
    }

    /// Same sound as `o` from the same start (where `self` is read `dt` seconds on).
    fn sounds_like(&self, dt: f64, o: &Atom) -> bool {
        let (gain, pan) = self.curves_at(dt);
        let gain_same = match (&gain, &o.gain) {
            (None, None) => true,
            (Some((g, s)), Some((h, t))) => {
                g.same(h)
                    && s.len() == t.len()
                    && s.iter().zip(t).all(|(a, b)| {
                        a.kind == b.kind
                            && a.curve == b.curve
                            && near(a.p0, b.p0)
                            && near(a.dp, b.dp)
                    })
            }
            _ => false,
        };
        let pan_same = match (&pan, &o.pan) {
            (None, None) => true,
            (Some(p), Some(q)) => p.same(q),
            _ => false,
        };
        self.track == o.track
            && self.asset == o.asset
            && self.speed == o.speed
            && gain_same
            && pan_same
    }

    fn describe(&self) -> String {
        let gain = match &self.gain {
            None => "no gain".to_string(),
            Some((g, _)) if g.eased.is_empty() && g.slope == 0.0 => format!("{:.1} dB", g.at),
            Some((g, _)) => format!("{:.1} dB and changing", g.at),
        };
        format!(
            "{} from {} on {} at {} ({})",
            self.asset,
            fmt_s(self.source),
            self.track,
            fmt_range(self.from, self.to),
            gain
        )
    }
}

/// The atoms of `item` outside `[a, b)`.
fn atoms_of(item: &AudioItem, a: Rational, b: Rational) -> Result<Vec<Atom>, String> {
    let mut cuts = vec![item.from, item.to];
    for g in &item.gain {
        cuts.extend([g.from, g.to]);
    }
    for p in &item.pan {
        cuts.extend([p.from, p.to]);
    }
    cuts.extend([a, b]);
    cuts.retain(|t| item.from <= *t && *t <= item.to);
    cuts.sort();
    cuts.dedup();
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let (x, y) = (w[0], w[1]);
        if a <= x && y <= b {
            continue;
        }
        let off = x.checked_sub(item.from).map_err(core)?;
        let source = item
            .source_from
            .checked_add(off.checked_mul(item.speed).map_err(core)?)
            .map_err(core)?;
        let gain = item.gain.iter().find(|g| g.from <= x && x < g.to).map(|g| {
            let span = [g.from, g.to, x];
            let mut sum = Sum::default();
            sum.add(g.db, &g.interp, g.u, span);
            sum.add_terms(&g.add, span);
            let len = g.to.to_f64() - g.from.to_f64();
            let sides = g
                .shapes
                .iter()
                .map(|s| {
                    let dp = if len > 0.0 {
                        (s.p[1] - s.p[0]) / len
                    } else {
                        0.0
                    };
                    Side {
                        kind: s.kind,
                        curve: s.curve,
                        p0: s.p[0] + dp * (x.to_f64() - g.from.to_f64()),
                        dp,
                    }
                })
                .collect();
            (sum, sides)
        });
        let pan = item.pan.iter().find(|p| p.from <= x && x < p.to).map(|p| {
            let span = [p.from, p.to, x];
            let mut sum = Sum::default();
            sum.add(p.pan, &p.interp, p.u, span);
            sum.add_terms(&p.add, span);
            sum
        });
        out.push(Atom {
            track: item.track.clone(),
            asset: item.asset.clone(),
            speed: item.speed,
            from: x,
            to: y,
            source,
            gain,
            pan,
        });
    }
    Ok(out)
}

/// Every atom of `project`'s timeline `tl` over `[0, end)` outside `[a, b)`, merged and sorted.
fn atoms(project: &Project, tl: &str, end: Rational, a: Rational, b: Rational) -> Outcome2 {
    let plan = match eval_audio(project, tl, Rational::zero(), end) {
        Ok(p) => p,
        Err(e) => return Ok(Err(core(e))),
    };
    let mut all = Vec::new();
    for item in &plan.items {
        all.extend(atoms_of(item, a, b)?);
    }
    all.sort_by(|x, y| (&x.track, x.from).cmp(&(&y.track, y.from)));
    let mut merged: Vec<Atom> = Vec::new();
    for atom in all {
        let mut joined = false;
        for m in merged.iter_mut().rev() {
            if m.track != atom.track || m.to != atom.from {
                continue;
            }
            let len = m.to.checked_sub(m.from).map_err(core)?;
            let next = m
                .source
                .checked_add(len.checked_mul(m.speed).map_err(core)?)
                .map_err(core)?;
            if next == atom.source && m.sounds_like(len.to_f64(), &atom) {
                m.to = atom.to;
                joined = true;
                break;
            }
        }
        if !joined {
            merged.push(atom);
        }
    }
    merged.sort_by(|x, y| {
        (&x.track, x.from, x.to, &x.asset, x.source)
            .cmp(&(&y.track, y.from, y.to, &y.asset, y.source))
    });
    Ok(Ok(merged))
}

/// Atoms, or why the audio cannot be read (a fail reason); `Err` a task error.
type Outcome2 = Result<Result<Vec<Atom>, String>, String>;

/// `None` when the main timeline of `after` sounds outside `[a, b)` as it did in `before`;
/// else the first difference, for a fail reason.
pub(super) fn outside(
    before: &Project,
    after: &Project,
    a: Rational,
    b: Rational,
) -> Result<Option<String>, String> {
    let Some(tl) = after.timelines.first() else {
        return Ok(Some("the project has no timeline".into()));
    };
    let Some(old) = before.timelines.iter().find(|t| t.id == tl.id) else {
        return Ok(Some(format!("the main timeline {} is not in setup", tl.id)));
    };
    let end = match (timeline_end(old)?, timeline_end(tl)?) {
        (None, None) => return Ok(None),
        (x, y) => x.max(y).unwrap_or_default(),
    };
    let (was, now) = match (
        atoms(before, &tl.id, end, a, b)?,
        atoms(after, &tl.id, end, a, b)?,
    ) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(e), _) => return Ok(Some(format!("the setup audio cannot be evaluated: {e}"))),
        (_, Err(e)) => return Ok(Some(format!("the audio cannot be evaluated: {e}"))),
    };
    for i in 0..was.len().max(now.len()) {
        let same = match (was.get(i), now.get(i)) {
            (Some(x), Some(y)) => {
                x.from == y.from && x.to == y.to && x.source == y.source && x.sounds_like(0.0, y)
            }
            _ => false,
        };
        if !same {
            let side = |a: Option<&Atom>| a.map_or_else(|| "nothing".to_string(), Atom::describe);
            return Ok(Some(format!(
                "{}, was {}",
                side(now.get(i)),
                side(was.get(i))
            )));
        }
    }
    Ok(None)
}

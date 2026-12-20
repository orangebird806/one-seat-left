//! Contrastive attribution of the actual handoff model, at the leaves
//! retained by the turn planner. Attribute five groups jointly, not neurons.
//! For each leaf we evaluate *every* subset of the changed input groups.
//! All legal root actions use the identical reference (a neutral handoff).
//! Hybrids are network probes only. They are never fed into the engine and
//! are not the alternative legal positions surfaced in questions.rs.
use super::Future;
use crate::insight::{
    equity::Table, four, four_value, general_value, mixed_value, population, reach, value,
};
use serde::Serialize;

#[derive(Default, Serialize)]
pub struct Next {
    pub continue_round: f64,
    pub clear: f64,
    pub backfire: f64,
    pub hit_us: f64,
    pub hit_others: f64,
}

impl Next {
    fn read(range: &reach::Range, logits: &[f32; 24]) -> Self {
        // Same reachability mask and softmax as Range::expected. The knockout
        // classes are mutually exclusive; a multi-kill including us counts once.
        let top = (0..reach::EVENTS)
            .filter(|&j| range.possible[j])
            .map(|j| logits[j + 5])
            .fold(f32::NEG_INFINITY, f32::max);
        let mut p = [0.; reach::EVENTS];
        for (j, v) in p.iter_mut().enumerate() {
            if range.possible[j] {
                *v = f64::from((logits[j + 5] - top).exp());
            }
        }
        let z = p.iter().sum::<f64>();
        Self {
            continue_round: p[0] / z,
            clear: p[1] / z,
            backfire: p[2] / z,
            hit_us: (p[3] + p[5] + p[7] + p[9]) / z,
            hit_others: (p[4] + p[6] + p[8]) / z,
        }
    }
    pub fn add(&mut self, other: &Self, w: f64) {
        self.continue_round += w * other.continue_round;
        self.clear += w * other.clear;
        self.backfire += w * other.backfire;
        self.hit_us += w * other.hit_us;
        self.hit_others += w * other.hit_others;
    }
}

const HEALTH: usize = 0;
const STONES: usize = 1;
const POINTS: usize = 2;
const THREATS: usize = 3;
const HINTS: usize = 4;
const GROUPS: usize = 5;
const MASKS: usize = 1 << GROUPS;

#[derive(Default, Serialize)]
pub struct Factors {
    pub health: f64,
    pub stones: f64,
    pub points: f64,
    pub threats: f64,
    pub hints: f64,
    pub settlement: f64,
}

impl Factors {
    fn from_network(parts: [f64; GROUPS]) -> Self {
        Self {
            health: parts[HEALTH],
            stones: parts[STONES],
            points: parts[POINTS],
            threats: parts[THREATS],
            hints: parts[HINTS],
            settlement: 0.,
        }
    }

    pub fn add(&mut self, f: &Self, w: f64) {
        self.health += w * f.health;
        self.stones += w * f.stones;
        self.points += w * f.points;
        self.threats += w * f.threats;
        self.hints += w * f.hints;
        self.settlement += w * f.settlement;
    }
    pub fn total(&self) -> f64 {
        self.health + self.stones + self.points + self.threats + self.hints + self.settlement
    }
}

// Group features after expansion so every actual endpoint is exactly the
// deployed model's input. Derived tactical effects belong with threats,
// independently of raw HP. Masks and payoff bounds move as one with them.
fn category(k: usize, n: usize) -> usize {
    match k {
        0..=7 | 11..=14 => POINTS,
        8..=10 | 216..=223 => STONES,
        15 => HEALTH,
        192..=195 if n == 4 => THREATS,
        16..=215 => match (k - 16) % 40 {
            1 | 9..=12 => HEALTH,
            2 | 4..=8 | 15 => POINTS,
            32..=39 if k >= 56 => HINTS,
            _ => STONES,
        },
        _ if k < 224 + 48 * n => match (k - 224) % 48 {
            0..=6 => POINTS,
            7 => HEALTH,
            _ => THREATS,
        },
        _ if n == 4 && k < crate::insight::awareness::INPUT => HINTS,
        _ if n == 4 && k >= reach::INPUT => HINTS,
        _ if n != 4 && k >= four::WIDE => HINTS,
        _ => THREATS,
    }
}

pub struct Assessment {
    pub factors: Factors,
    pub occlusion: Factors,
    pub value: f64,
    pub next: Option<Next>,
}

/// A nonterminal miss has exactly one handoff and no continuation choice.
/// Split what changed into the utterance counts and the response features
/// derived from those counts. Both are inputs to the same value model.
#[derive(Serialize)]
pub struct Echo {
    pub quiet: f64,
    pub counts_only: f64,
    pub response_only: f64,
    /// Model input q without and with the announcement, in play order.
    /// These are heuristics, NOT the listener's actual hand estimates.
    pub cues: Vec<[f32; 2]>,
    /// First miss only. All listeners retain the public utterance counters.
    /// Bit i lets the handoff network use its reaction cue for listener i,
    /// in the same order as cues. Zero is counts_only. All bits is reality
    /// in this model, not an observation of the actual players.
    pub responses: Vec<f64>,
    /// Same masks as responses, but test the opposite assumption:
    /// increase each included listener's guess by the amount by which
    /// the original heuristic decreased it, capped at one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reversed: Vec<f64>,
}

fn isolate<const D: usize>(
    n: usize,
    spell: usize,
    encode: impl Fn(usize) -> [f32; D],
    reprice: impl Fn(&[Option<f32>; 4], &mut [f32]),
    value: impl Fn(&[f32; D]) -> f64,
) -> Echo {
    let all = (1 << (n - 1)) - 1;
    let quiet = encode(0);
    let heard = encode(all);
    let head = if n == 4 { four::INPUT } else { four::WIDE };
    let record = |row: &mut [f32; D], source: &[f32; D]| {
        for i in 1..n {
            let start = head + 64 * i + 8 * (spell - 1);
            // recent / first / failed are the three raw listener counters.
            row[start..start + 3].copy_from_slice(&source[start..start + 3]);
        }
    };
    let mut response = heard;
    record(&mut response, &quiet);
    let mut cues = Vec::with_capacity(n - 1);
    for i in 1..n {
        let start = head + 64 * i + 8 * (spell - 1);
        cues.push([quiet[start + 6], heard[start + 6]]);
    }
    // Re-expand for every subset so aggregate pressure, risk and maximum
    // likelihood move consistently with the individual q estimates. A
    // feature-wise splice of the individual rows would miss interactions.
    let responses: Vec<_> = (0..=all)
        .map(|mask| {
            let mut row = if mask == 0 {
                quiet
            } else if mask == all {
                heard
            } else {
                encode(mask)
            };
            record(&mut row, &heard);
            value(&row)
        })
        .collect();
    // This is a stress test of one particular assumption, never a
    // prediction of the real listener. Keep all announcement counters.
    // Reuse the neutral handoff when none of the selected cues varied.
    let changed = cues
        .iter()
        .enumerate()
        .fold(0, |bits, (i, [before, after])| {
            if after < before && *before < 1. {
                bits | (1 << i)
            } else {
                bits
            }
        });
    let mut reversed = Vec::new();
    if changed != 0 {
        for mask in 0..=all {
            if mask == 0 {
                reversed.push(responses[0]);
            } else if mask & changed != mask {
                reversed.push(reversed[mask & changed]);
            } else {
                let mut row = quiet;
                let replace = std::array::from_fn(|i| {
                    (mask & (1 << i) != 0).then(|| {
                        let [before, after] = cues[i];
                        (2. * before - after).min(1.)
                    })
                });
                reprice(&replace, &mut row);
                record(&mut row, &heard);
                reversed.push(value(&row));
            }
        }
    }
    Echo {
        quiet: value(&quiet),
        counts_only: responses[0],
        response_only: value(&response),
        cues,
        responses,
        reversed,
    }
}

/// Exact grouped Shapley values of f(mask). An unchanged group is a dummy,
/// so only 2^k forwards are needed when k out of five groups changed.
fn split(active: usize, mut f: impl FnMut(usize) -> f64) -> ([f64; GROUPS], [f64; GROUPS], f64) {
    const FACT: [f64; 6] = [1., 1., 2., 6., 24., 120.];
    let mut scores = [0.; MASKS];
    let count = active.count_ones() as usize;
    let mut mask = active;
    loop {
        scores[mask] = f(mask);
        if mask == 0 {
            break;
        }
        mask = (mask - 1) & active;
    }
    let mut parts = [0.; GROUPS];
    for (k, part) in parts.iter_mut().enumerate() {
        let bit = 1 << k;
        if bit & active == 0 {
            continue;
        }
        let other = active ^ bit;
        let mut set = other;
        loop {
            let a = set.count_ones() as usize;
            *part +=
                (scores[set | bit] - scores[set]) * FACT[a] * FACT[count - a - 1] / FACT[count];
            if set == 0 {
                break;
            }
            set = (set - 1) & other;
        }
    }
    // Reuse exact full-minus-one passes. A feature group may participate
    // in several interactions, so unlike the averaged attribution, these
    // five effects must NOT be added together.
    let last = std::array::from_fn(|i| scores[active] - scores[active & !(1 << i)]);
    (parts, last, scores[active])
}

pub struct Oracle<'a> {
    reference: &'a Future,
    range: Option<reach::Range>,
    encoded: Vec<f32>,
    groups: Vec<usize>,
    pub base: f64,
    n: usize,
}

// Do not rebuild feature expansions on hybrid inputs. All the actual
// constraints (including impossible ending classes) come from a real leaf
// or the one common reference.
impl<'a> Oracle<'a> {
    pub fn new(reference: &'a Future, table: &Table, n: usize) -> Self {
        use value::Evaluator;
        let x = &reference.x;
        let c = &reference.clues;
        let range = (n == 4).then(|| reach::Range::new(x, table));
        let (encoded, model): (Vec<_>, &dyn Evaluator) = match &range {
            Some(r) if table.field.is_some() => {
                (population::adaptive(x, table, c, r).to_vec(), mixed_value())
            }
            Some(r) => (r.expand(&c.expand(x, table)).to_vec(), four_value()),
            None => (c.expand_all(x, n, table).to_vec(), general_value()),
        };
        let base = model.share(x, n, table, c);
        let groups = (0..encoded.len()).map(|i| 1 << category(i, n)).collect();
        Self {
            reference,
            range,
            encoded,
            groups,
            base,
            n,
        }
    }

    fn compare<const D: usize>(
        &self,
        y: &[f32; D],
        outcome: impl Fn(&[f32; D], bool) -> (f64, Option<Next>),
    ) -> Assessment {
        let mut active = 0;
        let mut changes = Vec::with_capacity(128);
        for (i, (&a, &b)) in self.encoded.iter().zip(y).enumerate() {
            if a != b {
                let bit = self.groups[i];
                active |= bit;
                changes.push((i, bit));
            }
        }
        // Use actual (unrounded) reach bounds for the final mask even
        // when clipping in the encoder left no differing reach entries.
        if self.range.is_some() {
            active |= 1 << THREATS;
        }
        let mut next = None;
        let mut input = *y;
        let (parts, last, value) = split(active, |set| {
            if set == 0 && active != 0 {
                return self.base;
            }
            for &(i, bit) in &changes {
                input[i] = if set & bit != 0 {
                    y[i]
                } else {
                    self.encoded[i]
                };
            }
            let (v, events) = outcome(&input, set & (1 << THREATS) != 0);
            if set == active {
                next = events;
            }
            v
        });
        Assessment {
            factors: Factors::from_network(parts),
            occlusion: Factors::from_network(last),
            value,
            next,
        }
    }

    pub fn evaluate(&self, future: &Future, table: &Table) -> Assessment {
        let c = &future.clues;
        let x = &future.x;
        // Equity multipliers are immutable for the whole root search.
        let prior = &self.reference.x;
        if let Some(first) = &self.range {
            let r = reach::Range::new(x, table);
            let combine = |raw: [f32; 24], changed: bool| {
                let cases = if changed { &r } else { first };
                let continuation = value::share(prior, 4, raw[..5].try_into().unwrap());
                (
                    cases.expected(&raw, continuation),
                    Some(Next::read(cases, &raw)),
                )
            };
            if table.field.is_some() {
                self.compare(&population::adaptive(x, table, c, &r), |y, flag| {
                    combine(mixed_value().logits(y), flag)
                })
            } else {
                self.compare(&r.expand(&c.expand(x, table)), |y, flag| {
                    combine(four_value().logits(y), flag)
                })
            }
        } else {
            self.compare(&c.expand_all(x, self.n, table), |y, _| {
                (value::share(prior, self.n, general_value().logits(y)), None)
            })
        }
    }

    pub fn missed(&self, future: &Future, table: &Table, spell: usize) -> Echo {
        let x = &future.x;
        let c = future.clues;
        let reactions = |mask| c.listeners(self.reference.clues, mask);
        let reprice = |replace: &[Option<f32>; 4], row: &mut [f32]| {
            reactions(0).reprice(x, self.n, spell, replace, row)
        };
        if self.n == 4 {
            let r = reach::Range::new(x, table);
            let score =
                |raw: [f32; 24]| r.expected(&raw, value::share(x, 4, raw[..5].try_into().unwrap()));
            if table.field.is_some() {
                isolate(
                    4,
                    spell,
                    |mask| population::adaptive(x, table, &reactions(mask), &r),
                    reprice,
                    |row| score(mixed_value().logits(row)),
                )
            } else {
                isolate(
                    4,
                    spell,
                    |mask| r.expand(&reactions(mask).expand(x, table)),
                    reprice,
                    |row| score(four_value().logits(row)),
                )
            }
        } else {
            isolate(
                self.n,
                spell,
                |mask| reactions(mask).expand_all(x, self.n, table),
                reprice,
                |row| value::share(x, self.n, general_value().logits(row)),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reactions_recompute_joint_inputs_but_keep_the_declaration() {
        let first = four::INPUT + 2 * 8;
        let input = |mask: usize| {
            let mut row = [0.; crate::insight::awareness::INPUT];
            let mut peak = 0.0f32;
            for j in 0..3 {
                let start = first + 64 * (j + 1);
                let on = mask & (1 << j) != 0;
                if on {
                    row[start..start + 3].fill(1.);
                }
                let q = (j + 1) as f32 * (if on { 0.125 } else { 0.25 });
                row[start + 6] = q;
                peak = peak.max(q);
            }
            row[first + 7] = peak;
            row
        };
        // The peak can move to a different listener, so restoring the
        // individual q inputs without the maximum would fail this test.
        let eval = |row: &[f32; crate::insight::awareness::INPUT]| {
            let mut x = row[first + 7];
            for j in 1..4 {
                let start = first + 64 * j;
                x += row[start..start + 3].iter().sum::<f32>() + row[start + 6];
            }
            f64::from(x)
        };
        let flip = |replace: &[Option<f32>; 4], row: &mut [f32]| {
            let mut peak = 0.0f32;
            for (i, p) in replace.iter().take(3).enumerate() {
                let start = first + 64 * (i + 1);
                if let Some(v) = p {
                    row[start + 6] = *v;
                }
                peak = peak.max(row[start + 6]);
            }
            row[first + 7] = peak;
        };
        let e = isolate(4, 3, input, flip, eval);
        assert_eq!(e.responses.len(), 8);
        for (mask, &actual) in e.responses.iter().enumerate() {
            let expected = eval(&input(mask)) + 3. * (3. - f64::from(mask.count_ones()));
            assert_eq!(actual, expected);
        }
        assert_eq!(e.reversed.len(), 8);
        for (mask, &v) in e.reversed.iter().enumerate() {
            let mut q = [0.25_f64, 0.5, 0.75];
            for (j, x) in q.iter_mut().enumerate() {
                if mask & (1 << j) != 0 {
                    *x = (*x * 1.5).min(1.);
                }
            }
            assert_eq!(
                v,
                9. + q.iter().sum::<f64>() + q.into_iter().fold(0., f64::max)
            );
        }
        assert_eq!(e.quiet, eval(&input(0)));
        assert_eq!(e.response_only, eval(&input(7)) - 9.);
        assert_eq!(e.counts_only, e.responses[0]);
        assert_eq!(e.cues, [[0.25, 0.125], [0.5, 0.25], [0.75, 0.375]]);
    }

    #[test]
    fn interactions_are_shared_without_counting_inactive_groups() {
        // A solo benefit, a penalty and a joint effect.
        let mut calls = 0;
        let (v, last, total) = split(0b10101, |mask| {
            calls += 1;
            let a = f64::from(mask & 1 != 0);
            let b = f64::from(mask & 4 != 0);
            let c = f64::from(mask & 16 != 0);
            0.2 + 0.4 * a - 0.1 * c + 0.3 * a * b
        });
        for (a, b) in v.into_iter().zip([0.55, 0., 0.15, 0., -0.1]) {
            assert!((a - b).abs() < 1e-12);
        }
        assert_eq!(calls, 8);
        for (a, b) in last.into_iter().zip([0.7, 0., 0.3, 0., -0.1]) {
            assert!((a - b).abs() < 1e-12);
        }
        assert!((total - 0.2 - v.iter().sum::<f64>()).abs() < 1e-12);
    }

    #[test]
    fn every_mask_matches_a_direct_full_minus_one_probe() {
        let model = |mask: usize| (((mask + 47) * (mask + 97)) % 241) as f64 / 241.;
        for active in 0..MASKS {
            let (parts, last, total) = split(active, model);
            assert_eq!(total, model(active));
            assert!((total - model(0) - parts.iter().sum::<f64>()).abs() < 1e-12);
            for (j, effect) in last.into_iter().enumerate() {
                assert_eq!(effect, total - model(active & !(1 << j)));
            }
        }
    }
}

//! Reuse an opponent's public cast history across all hypothetical hands.
//!
//! With current unseen counts u, an urn-model posterior has the form
//! P(h) ∝ F(h) ∏ C(u_s,h_s). Visible outside removals change u but cancel out
//! of F. Playing a copy shifts F and divides by the old multiplicity. Drawing
//! one produces a mixture over which of the new hand's stones was drawn.
//! Thus F depends only on the public trace, not u. All spells the player has
//! never attempted can share one bucket until the final marginalization.
use super::history::{Evidence, Seat};
use crate::belief::{COMBINATIONS as C, Hand};
use std::{collections::BTreeMap, sync::OnceLock};

struct Shape {
    counts: Hand, // slot 0 is the aggregate of all unattempted spells
    inc: [usize; 9],
    dec: [usize; 9],
}
type Shapes = [Vec<Shape>; 6];

fn shapes(types: usize) -> &'static Shapes {
    static ALL: [OnceLock<Shapes>; 9] = [const { OnceLock::new() }; 9];
    ALL[types].get_or_init(|| {
        fn rec(h: &mut Hand, s: usize, k: u8, vec: &mut Vec<Hand>) {
            if s == 0 {
                h[0] = k;
                vec.push(*h);
                return;
            }
            for j in 0..=k {
                h[s] = j;
                rec(h, s - 1, k - j, vec);
            }
        }
        let hands: [Vec<Hand>; 6] = std::array::from_fn(|k| {
            let mut v = vec![];
            rec(&mut [0; 9], types, k as u8, &mut v);
            v
        });
        let index: [BTreeMap<Hand, usize>; 6] = std::array::from_fn(|k| {
            hands[k]
                .iter()
                .copied()
                .enumerate()
                .map(|(i, h)| (h, i))
                .collect()
        });
        std::array::from_fn(|k| {
            hands[k]
                .iter()
                .map(|&counts| {
                    let mut shape = Shape {
                        counts,
                        inc: [0; 9],
                        dec: [0; 9],
                    };
                    for i in 0..=types {
                        if k < 5 {
                            let mut h = counts;
                            h[i] += 1;
                            shape.inc[i] = index[k + 1][&h];
                        }
                        if counts[i] > 0 {
                            let mut h = counts;
                            h[i] -= 1;
                            shape.dec[i] = index[k - 1][&h];
                        }
                    }
                    shape
                })
                .collect()
        })
    })
}

pub struct EvidenceWeights {
    terms: Vec<(Hand, f64)>,
    active: Vec<usize>,
    inactive: Vec<usize>,
}
#[derive(Default)]
pub struct Chances {
    pub prob: [f64; 9],
    pub many: [f64; 9],
    /// P(at least one of each distinct spell), if requested.
    pub pair: [[f64; 9]; 9],
    /// P(exactly k copies of a spell), used only for secret-conditioned inputs.
    pub counts: [[f64; 6]; 9],
}
impl EvidenceWeights {
    pub fn new(seat: &Seat) -> Self {
        let mut index = [0; 9];
        let mut active = vec![];
        let mut inactive = vec![];
        for s in 1..=8 {
            if seat.played[s] > 0 || seat.absent[s] != 255 {
                active.push(s);
                index[s] = active.len();
            } else {
                inactive.push(s);
            }
        }
        let m = active.len();
        let shape = shapes(m);
        let mut k = seat.initial as usize;
        let mut w = vec![1.; shape[k].len()];
        let mut next = vec![];
        for &obs in &seat.evidence {
            match obs {
                Evidence::Absent(s) => {
                    let a = index[s as usize];
                    for (v, h) in w.iter_mut().zip(&shape[k]) {
                        if h.counts[a] > 0 {
                            *v = 0.;
                        }
                    }
                }
                Evidence::Played(s) if k > 0 => {
                    let a = index[s as usize];
                    k -= 1;
                    next.clear();
                    for h in &shape[k] {
                        next.push(w[h.inc[a]] / (h.counts[a] + 1) as f64);
                    }
                    std::mem::swap(&mut w, &mut next);
                }
                Evidence::Draw if k < 5 => {
                    k += 1;
                    next.clear();
                    for h in &shape[k] {
                        let mut sum = 0.;
                        for i in 0..=m {
                            sum += h.counts[i] as f64 * w[h.dec[i]];
                        }
                        next.push(sum / k as f64);
                    }
                    std::mem::swap(&mut w, &mut next);
                }
                _ => {}
            }
        }
        let terms = shape[k]
            .iter()
            .zip(w)
            .filter(|(_, w)| *w > 0.)
            .map(|(h, w)| (h.counts, w))
            .collect();
        Self {
            terms,
            active,
            inactive,
        }
    }

    fn key(&self, hand: &Hand) -> Hand {
        let mut key = [0; 9];
        key[0] = self.inactive.iter().map(|&s| hand[s]).sum();
        for (i, &s) in self.active.iter().enumerate() {
            key[i + 1] = hand[s];
        }
        key
    }

    /// Is this multiset consistent with the seat's own publicly observed
    /// successes, misses and refills? The caller checks the inventory.
    pub(super) fn supports(&self, hand: &Hand) -> bool {
        let k = self.key(hand);
        self.terms.iter().any(|(counts, _)| *counts == k)
    }

    /// Reconstruct physical memory for a simulated opponent. This only uses
    /// publicly witnessed casts, misses and draw counts, never the face of a
    /// private stone outside the sampled information set.
    pub(super) fn condition(&self, b: &mut crate::belief::Belief) -> Result<(), String> {
        let weights: BTreeMap<Hand, f64> = self.terms.iter().copied().collect();
        for h in &mut b.hypotheses {
            h.weight *= weights.get(&self.key(&h.hand)).copied().unwrap_or(0.);
        }
        b.normalize()
    }

    pub fn at(&self, pool: Hand) -> Chances {
        self.compute::<false, false>(pool)
    }
    pub fn with_pairs(&self, pool: Hand) -> Chances {
        self.compute::<true, false>(pool)
    }
    pub(super) fn with_counts(&self, pool: Hand) -> Chances {
        self.compute::<true, true>(pool)
    }
    fn compute<const PAIR: bool, const COUNTS: bool>(&self, pool: Hand) -> Chances {
        let mut p = Chances::default();
        let other = self
            .inactive
            .iter()
            .map(|&s| pool[s] as usize)
            .sum::<usize>();
        let mut buckets = [0.; 6];
        let mut with_active = [[0.; 6]; 9];
        let mut total = 0.;
        for &(h, w) in &self.terms {
            let k = h[0] as usize;
            let mut mass = w * C[other][k];
            if mass == 0. {
                continue;
            }
            for (j, &s) in self.active.iter().enumerate() {
                mass *= C[pool[s] as usize][h[1 + j] as usize];
            }
            if mass == 0. {
                continue;
            }
            total += mass;
            buckets[k] += mass;
            for (j, &s) in self.active.iter().enumerate() {
                if COUNTS {
                    p.counts[s][h[1 + j] as usize] += mass;
                }
                if h[j + 1] > 0 {
                    p.prob[s] += mass;
                    if PAIR {
                        with_active[s][k] += mass;
                        for (i, &other) in self.active[..j].iter().enumerate() {
                            if h[i + 1] > 0 {
                                p.pair[s][other] += mass;
                            }
                        }
                    }
                }
                if h[j + 1] > 1 {
                    p.many[s] += mass;
                }
            }
        }
        // The observations can be inconsistent in a caller-supplied partial
        // history. A zero likelihood must not generate non-finite features.
        if total <= 0. {
            return p;
        }
        for (k, &mass) in buckets.iter().enumerate().skip(1) {
            if mass == 0. {
                continue;
            }
            let weight = mass / C[other][k];
            for (j, &s) in self.inactive.iter().enumerate() {
                let count = pool[s] as usize;
                let missing = other - count;
                if COUNTS {
                    for t in 1..=k.min(count) {
                        p.counts[s][t] += weight * C[count][t] * C[missing][k - t];
                    }
                }
                let any = C[other][k] - C[missing][k];
                p.prob[s] += weight * any;
                p.many[s] += weight * (any - count as f64 * C[missing][k - 1]);
                if PAIR {
                    for &r in &self.active {
                        p.pair[s.max(r)][s.min(r)] += with_active[r][k] * any / C[other][k];
                    }
                    for &r in &self.inactive[..j] {
                        let t = pool[r] as usize;
                        let joint = any - C[other - t][k] + C[missing - t][k];
                        p.pair[s][r] += weight * joint;
                    }
                }
            }
        }
        for s in 1..=8 {
            p.prob[s] /= total;
            p.many[s] /= total;
            if COUNTS {
                p.counts[s][0] = 1. - p.prob[s];
                for mass in &mut p.counts[s][1..] {
                    *mass /= total;
                }
            }
            if PAIR {
                for r in 1..s {
                    p.pair[s][r] /= total;
                    p.pair[r][s] = p.pair[s][r];
                }
                p.pair[s][s] = p.many[s];
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{belief::Belief, insight::History, rng::Rng};
    use magician_engine::{Game, Phase};
    #[test]
    fn trace_factor_matches_full_conditioning_with_refills_and_secrets() {
        let mut rng = Rng(9027);
        for n in 2..=5 {
            for seed in 0..9 {
                let mut g = Game::new(n, seed, 0).unwrap();
                g.record_events = false;
                let mut history = History::default();
                let mut memory: Vec<_> = (0..n)
                    .map(|i| Belief::new(&g.observe(Some(i))).unwrap())
                    .collect();
                while g.phase != Phase::Finished {
                    history.update(&g.observe(None));
                    for (i, b) in memory.iter_mut().enumerate() {
                        b.update(&g.observe(Some(i))).unwrap();
                        let f = EvidenceWeights::new(&history.seats[i]).with_counts(b.unseen);
                        let expected = b.probabilities();
                        for s in 1..=8 {
                            let mut histogram = [0.; 6];
                            for h in &b.hypotheses {
                                histogram[h.hand[s] as usize] += h.weight;
                            }
                            for (k, &mass) in histogram.iter().enumerate() {
                                assert!((f.counts[s][k] - mass).abs() < 1e-10);
                            }
                            let many = b
                                .hypotheses
                                .iter()
                                .filter(|h| h.hand[s] > 1)
                                .map(|h| h.weight)
                                .sum::<f64>();
                            assert!((f.prob[s] - expected[s]).abs() < 1e-10);
                            assert!((f.many[s] - many).abs() < 1e-10);
                            assert_eq!(f.pair[s][s], f.many[s]);
                            if seed == 0 {
                                for r in 1..s {
                                    let joint = b
                                        .hypotheses
                                        .iter()
                                        .filter(|h| h.hand[s] > 0 && h.hand[r] > 0)
                                        .map(|h| h.weight)
                                        .sum::<f64>();
                                    assert!((f.pair[s][r] - joint).abs() < 1e-10);
                                }
                            }
                        }
                    }
                    let a = g.legal_actions(g.turn);
                    g.step(g.turn, a[rng.index(a.len())].clone()).unwrap();
                }
            }
        }
    }
}

//! Two different decisions involving a listener. Keep the near-tie
//! preference separate from a head-to-head forecast of a deliberate miss.
use super::super::{
    disguise,
    equity::{Position, Table},
    observer::Memory,
    opponent_model,
    physical::EvidenceWeights,
    signal::Forecast,
    turn,
};
use crate::belief::Belief;
use magician_engine::Observation;
use serde::Serialize;

#[derive(Serialize)]
pub struct Misdirection {
    pub normal: usize,
    /// Two predictions on the same scale. In particular ordinary can
    /// differ from the independent turn planner's value for normal.
    pub ordinary: f64,
    pub expected: f64,
    /// The actual mixture in the forecast, in the order of replies.
    pub weights: [f64; 3],
    pub margin: f64,
    pub checks: [bool; 5],
    /// Trust, guard against a bluff, ignore the announcement.
    pub replies: [f64; 3],
    /// Change in our win share relative to the ordinary move in each reading.
    pub trust_change: f64,
    pub guard_change: f64,
    pub ignore_change: f64,
    /// Which dragon rolls win the match outright if the next seat casts it?
    /// Rows are ordered by the damage from our own miss. This is an exact
    /// conditional rule calculation, independent of response probabilities.
    pub winning_rolls: [Vec<u8>; 3],
}

impl Misdirection {
    pub(super) fn from_forecast(
        o: &Observation,
        table: &Table,
        normal: usize,
        f: Forecast,
        ignore: f64,
    ) -> Option<Self> {
        let c = f.comparison?;
        let p = Position::new(o);
        debug_assert!(p.hp[0] > 3 && p.score[1] + p.secret[1] >= 5);
        let winning_rolls = std::array::from_fn(|miss| {
            let mut after = p;
            after.hp[0] -= miss as u8 + 1;
            (1..=3)
                .filter(|&roll| {
                    let q = after.hit(1, 1, roll);
                    let clear = q.hand[1] == 0;
                    (clear || q.hp[..q.n].contains(&0)) && q.finish(table, 1, true, clear)[1] == 1.
                })
                .collect()
        });
        debug_assert!(f.learned);
        let weights = [1. - f.skeptical, f.skeptical - ignore, ignore];
        let gain = weights[0] * c.trust_change
            + weights[1] * c.guard_change
            + weights[2] * (c.trust_change - c.influence);
        debug_assert!((gain - (f.expected() - f.ordinary)).abs() < 1e-8);
        Some(Self {
            normal,
            ordinary: f.ordinary,
            expected: f.expected(),
            weights,
            margin: f.learned_margin(),
            checks: f.learned_checks()?,
            replies: c.replies,
            trust_change: c.trust_change,
            guard_change: c.guard_change,
            // influence = feint/trust - feint/ignore. The ordinary
            // comparator is identical for those two cases.
            ignore_change: c.trust_change - c.influence,
            winning_rolls,
        })
    }
}

/// The speaker can see the listener's stones. The listener cannot. These
/// likelihoods come from the very same comparison used by the playing bot.
#[derive(Default, Serialize)]
pub(in crate::insight) struct Listener {
    pub seat: usize,
    pub visible: [f64; 9],
    pub average: [f64; 9],
    pub costs: [f64; 9],
    pub without: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    swaps: Vec<Swap>,
}

#[derive(Serialize)]
struct Swap {
    stone: usize,
    alternatives: Vec<Alternative>,
}

#[derive(Serialize)]
struct Alternative {
    stone: usize,
    normal: f64,
    chosen: f64,
}

impl Listener {
    /// Recompute the *announcement likelihood* with one visible stone
    /// changed. This is a diagnostic of the exact proxy used by the bot,
    /// not a new win estimate or a claim about what the listener believes.
    /// Hold all other visible faces, history, order and HP fixed. Require
    /// that a replacement can come from outside our uncertain hand and
    /// that the listener's public history supports the resulting multiset.
    fn probe(&mut self, o: &Observation, b: &Belief, m: &Memory, normal: usize, chosen: usize) {
        let offset = (self.seat + 4 - b.seat) % 4;
        let model = opponent_model(4);
        let Some((view, known)) = disguise::speaker(o, m, model, offset) else {
            return;
        };
        debug_assert_eq!(disguise::choice(model, &view, &known, false), self.visible);
        let history = EvidenceWeights::new(&m.history.seats[self.seat]);
        let possible: Vec<_> = (1..=8)
            .filter(|&s| {
                b.hypotheses
                    .iter()
                    .any(|h| h.weight > 0. && h.hand[s] < b.unseen[s])
            })
            .collect();
        for stone in 1..=8 {
            if known[stone] == 0 {
                continue;
            }
            let mut alternatives = vec![];
            for &to in &possible {
                if stone == to {
                    continue;
                }
                let mut replacement = known;
                replacement[stone] -= 1;
                replacement[to] += 1;
                if !history.supports(&replacement) {
                    continue;
                }
                let likelihood = disguise::choice(model, &view, &replacement, false);
                alternatives.push(Alternative {
                    stone: to,
                    normal: likelihood[normal],
                    chosen: likelihood[chosen],
                });
            }
            if !alternatives.is_empty() {
                self.swaps.push(Swap {
                    stone,
                    alternatives,
                });
            }
        }
    }
}

#[derive(Default)]
pub(in crate::insight) struct Audience {
    pub listeners: Vec<Listener>,
    pub limit: f64,
}

#[derive(Serialize)]
pub struct Discretion {
    pub normal: usize,
    /// Per listener, in absolute seat order. Positive values favour
    /// the recommendation. This term is a preference, not a probability.
    pub advantage: Vec<f64>,
    listeners: Vec<Listener>,
    limit: f64,
}

impl Audience {
    /// Re-rank the very same shortlist, dropping only the cost for one
    /// listener. Keep all other estimates, including the style mix, fixed.
    pub(super) fn explain(
        mut self,
        initial: usize,
        result: &turn::Result,
        o: &Observation,
        b: &Belief,
        m: &Memory,
    ) -> Discretion {
        let n = o.players.len();
        let mut advantage = vec![0.; n];
        for skip in 0..self.listeners.len() {
            let mut score = result.values;
            for (j, other) in self.listeners.iter().enumerate() {
                if j != skip {
                    for (v, cost) in score.iter_mut().zip(other.costs) {
                        *v -= cost;
                    }
                }
            }
            let mut choice = initial;
            for (k, &v) in result.values.iter().enumerate() {
                if v > result.values[initial] - self.limit && score[k] > score[choice] + 1e-12 {
                    choice = k;
                }
            }
            let item = &mut self.listeners[skip];
            item.without = choice;
            advantage[item.seat] = item.costs[initial] - item.costs[result.choice];
            if advantage[item.seat] > 1e-8 {
                item.probe(o, b, m, initial, result.choice);
            }
        }
        Discretion {
            normal: initial,
            advantage,
            listeners: self.listeners,
            limit: self.limit,
        }
    }
}

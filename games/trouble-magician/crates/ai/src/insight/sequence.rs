//! Relative-seat clues and the public incentive for a second cast.
//! The learner and the counterfactual observer use exactly the same encoder.
use super::{History, observer::View, physical::Chances, reader::unit};
use crate::policy::{self, Weights};
use magician_engine::{Action, Observation};

pub const FIXED: usize = 96;
pub const VARIABLE: usize = 64;
pub const EXTRA: usize = FIXED + VARIABLE;

pub struct Sequence {
    pub fixed: [f32; FIXED],
    // [first cast][risk model][0/1 hit probability][second cast]
    follow: [[[[f64; 9]; 2]; 2]; 9],
}

impl Sequence {
    pub fn new(o: &Observation, actor: usize, h: &History) -> Self {
        let n = o.players.len();
        let mut fixed = [0.; FIXED];
        for s in 1..=8 {
            // A declaration increments everyone else's counters. Recover
            // the speaker, even if their hand has since been replenished.
            let openings = h.seats[..n]
                .iter()
                .map(|j| u16::from(j.first[s]))
                .sum::<u16>()
                / (n - 1) as u16;
            let failures = h.seats[..n]
                .iter()
                .map(|j| u16::from(j.failed[s]))
                .sum::<u16>()
                / (n - 1) as u16;
            for offset in 1..n {
                // Left, non-neighbors, right. Average the two far seats at 5p.
                let j = if offset == 1 {
                    0
                } else if offset == n - 1 {
                    2
                } else {
                    1
                };
                let scale = if n == 5 && j == 1 { 0.5 } else { 1. };
                let other = &h.seats[(actor + offset) % n];
                let k = j * 32 + (s - 1) * 4;
                let values = [
                    openings.saturating_sub(u16::from(other.first[s])) as f32 / 2.,
                    other.played[s] as f32 / 3.,
                    failures.saturating_sub(u16::from(other.failed[s])) as f32 / 2.,
                    other.absent[s].min(4) as f32 / 4.,
                ];
                for z in 0..4 {
                    fixed[k + z] += values[z] * scale;
                }
            }
        }
        let fixed = fixed.map(unit);
        let mut follow = [[[[0.; 9]; 2]; 2]; 9];
        if o.players[actor].hand_count > 1 {
            for spell in o.minimum..=8 {
                // The die mean is only a feature of the opponent model. The
                // acting player's own search enumerates each possible roll.
                let mut child = crate::planner::project(o, spell, 2);
                child.viewer = Some(actor);
                for (i, w) in [
                    Weights::default(),
                    Weights {
                        damage: 0.7,
                        risk: 0.65,
                        ..Default::default()
                    },
                ]
                .iter()
                .enumerate()
                {
                    for (side, row) in follow[spell as usize][i].iter_mut().enumerate() {
                        for (action, v) in
                            policy::tactical_values_with(&child, &[side as f64; 9], w)
                        {
                            if let Action::Cast { spell: next } = action {
                                row[next as usize] = v;
                            }
                        }
                    }
                }
            }
        }
        Self { fixed, follow }
    }

    pub fn variable(&self, v: &View, c: &Chances) -> [f32; VARIABLE] {
        let mut x = [0.; VARIABLE];
        let mut scores = [[0.; 9]; 2];
        let mut best = [0, 0];
        for s in 1..=8 {
            let p = c.prob[s];
            if !v.legal[s] {
                continue;
            }
            let idx = (s - 1) * 8;
            let mut future = [0.0f64; 2];
            if p > 0. && v.frame.hand > 1 {
                for r in s..=8 {
                    let q = (c.pair[s][r] / p).clamp(0., 1.);
                    if q == 0. {
                        continue;
                    }
                    if r == s {
                        x[idx] = unit(q as f32);
                    }
                    x[idx + 1] = x[idx + 1].max(unit(q as f32));
                    for i in 0..2 {
                        let next = &self.follow[s][i];
                        future[i] = future[i].max((1. - q) * next[0][r] + q * next[1][r]);
                    }
                }
            }
            for i in 0..2 {
                let a = &v.scores[i];
                scores[i][s] = (1. - p) * a[0][s] + p * (a[1][s] + 0.8 * future[i]);
                if !v.legal[best[i]] || scores[i][s] > scores[i][best[i]] + 1e-10 {
                    best[i] = s;
                }
                x[idx + 2 + i] = unit((future[i] / 3.) as f32);
            }
        }
        for s in 1..=8 {
            if !v.legal[s] {
                continue;
            }
            let idx = (s - 1) * 8;
            for i in 0..2 {
                x[idx + 4 + i * 2] = f32::from(s == best[i]);
                x[idx + 5 + i * 2] = unit((1. + 0.8 * (scores[i][s] - scores[i][best[i]])) as f32);
            }
        }
        x
    }
}

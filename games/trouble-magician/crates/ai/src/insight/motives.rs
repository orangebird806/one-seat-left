//! Estimate why a player might prefer a spell to the one with the best odds.
//! End-of-round stakes are public, conditional move preferences depend on the
//! hand the speaker sees. Never use the hidden faces of their private stones.
use super::{
    History,
    equity::Position,
    observer::{View, WIDE},
    reader::unit,
};
use magician_engine::Observation;

pub const EXTRA: usize = 128;
pub const FIXED: usize = 64;
pub struct Motives {
    pub fixed: [f32; FIXED],
    chance: [f32; 9],
    change: [f32; 9],
    penalty: [f32; 9],
    discount: [f32; 9],
}

impl Motives {
    pub fn new(o: &Observation, actor: usize, h: &History) -> Self {
        let p = Position::relative(o, actor);
        let table = super::equity_table();
        let start = table.start(p.n, p.score, 1);
        let mut result = Self {
            fixed: [0.; FIXED],
            chance: [0.; 9],
            change: [0.; 9],
            penalty: [0.; 9],
            discount: [1.; 9],
        };
        let x = &mut result.fixed;
        for j in 0..p.n {
            let secured = p.score[j] + p.secret[j];
            x[j * 6..j * 6 + 6].copy_from_slice(&[
                f32::from(p.hp[j]) / 6.,
                f32::from(p.hand[j]) / 5.,
                start[j],
                f32::from(p.score[j]) / 7.,
                f32::from(secured >= 5),
                f32::from(secured >= 7),
            ]);
        }
        let mut suicide = p;
        suicide.hp[0] = 0;
        let lose = suicide.finish(table, 0, false, false)[0];
        x[30] = lose;
        x[31] = p.finish(table, 0, true, true)[0];
        let seat = &h.seats[actor];
        for s in 1..=8 {
            let m = 32 + 4 * (s - 1);
            let dice = if s == 1 { 3 } else { 1 };
            let mut win = 0.;
            let mut gain = 0.;
            let mut end = 0.;
            let mut death = 0.;
            for die in 1..=dice {
                let hit = p.hit(0, s, die);
                let weight = 1. / f32::from(dice);
                if hit.hand[0] == 0 || hit.hp[1..p.n].contains(&0) {
                    let share = hit.finish(table, 0, true, hit.hand[0] == 0)[0];
                    end += weight;
                    gain += (share - start[0]) * weight;
                    win += weight * f32::from(share >= 0.999);
                }
                death += weight * f32::from(p.hp[0] <= die);
            }
            result.chance[s] = end;
            result.change[s] = gain;
            result.penalty[s] = death * (start[0] - lose);
            // An approximate cue, never a rule. Seeing the neighbors recently
            // attempt a rare spell can make a reader discount their own odds.
            let recent = seat.recent[s] as f32 + seat.recent_first[s] as f32;
            let earlier = (seat.signals[s] - seat.recent[s]) as f32;
            result.discount[s] = 0.48 * recent + 0.18 * earlier;
            x[m..m + 4].copy_from_slice(&[end, win, 0.5 + gain * 0.5, death]);
        }
        result.fixed = x.map(unit);
        result
    }

    pub fn variable(&self, v: &View, x: &[f32; WIDE]) -> [f32; EXTRA - FIXED] {
        let mut y = [0.; EXTRA - FIXED];
        let mut importance = [0f32; 9];
        let mut adjusted = [0f32; 9];
        let mut best = v.legal.iter().position(|&ok| ok).unwrap_or(0);
        let mut safest = best;
        for s in 1..=8 {
            if !v.legal[s] {
                continue;
            }
            let b = 208 + (s - 1) * 14;
            let z = 320 + 96 + (s - 1) * 8;
            let a = (s - 1) * 8;
            let p = x[b + 4];
            let copies = (x[b] * 8.).round();
            let q = p / (1. + (1. - p) * self.discount[s] * 3. / copies.max(1.));
            adjusted[s] = q;
            let change = q * self.change[s] - (1. - q) * self.penalty[s];
            let chain = x[z + 1];
            let tactical = v.scores[1][0][s] as f32 * (1. - q) + v.scores[1][1][s] as f32 * q;
            let ordinary = (1. - self.chance[s]) * (tactical + q * 2.4 * x[z + 3]) * 0.05;
            importance[s] = ordinary + change;
            if importance[s] > importance[best] {
                best = s;
            }
            if adjusted[s] >= adjusted[safest] {
                safest = s;
            }
            y[a..a + 5].copy_from_slice(&[
                q,
                q * chain,
                0.5 + change * 0.5,
                self.chance[s] * p,
                0.5 + ordinary,
            ]);
        }
        for s in 1..=8 {
            if !v.legal[s] {
                continue;
            }
            let a = (s - 1) * 8;
            y[a + 5..a + 8].copy_from_slice(&[
                f32::from(best == s),
                f32::from(safest == s),
                1. + 3. * (importance[s] - importance[best]),
            ]);
        }
        y.map(unit)
    }
}

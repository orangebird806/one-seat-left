//! Bound what the next seat can do in their entire turn. The previous actor
//! can see their stones. They cannot see the other player's private information
//! or decide for them. Enumerate possible results, then learn their frequencies.
use super::{
    awareness::{self, Clues},
    equity::{Position, Table},
    four, population,
    reader::unit,
    value::{self, Evaluator},
};

pub const INPUT: usize = awareness::INPUT + 32;
pub const EVENTS: usize = 10;
pub type Model = four::Endgame<INPUT, 24>;

/// 0 passes play on, 1 clears, 2 dies by backfire. 3..9 identify a
/// non-empty knockout by its exact set of victims among seats 0, 2, 3.
pub fn knockout(hp: [u8; 5]) -> usize {
    let victims =
        usize::from(hp[0] == 0) + 2 * usize::from(hp[2] == 0) + 4 * usize::from(hp[3] == 0);
    debug_assert!(victims > 0);
    2 + victims
}

pub struct Range {
    pub possible: [bool; EVENTS],
    pub low: [f32; EVENTS],
    pub high: [f32; EVENTS],
}

impl Range {
    pub fn new(x: &[f32; value::INPUT], table: &Table) -> Self {
        let p = four::position(x, 4);
        let mut hand = Self::stones(x, p);
        let mut range = Self::empty();
        range.visit(p, &mut hand, 1, table);
        range.close();
        range
    }

    fn stones(x: &[f32; value::INPUT], p: Position) -> [u8; 9] {
        let mut hand = [0; 9];
        for j in 0..8 {
            hand[j + 1] = (4. * x[16 + 40 + 16 + j]).round() as u8;
        }
        // The handoff representation saturates at four copies. A five-stone
        // hand of the same spell can be recovered from the public hand count.
        if p.hand[1] == 5 && hand.iter().sum::<u8>() == 4 {
            let copies = hand
                .iter_mut()
                .find(|n| **n == 4)
                .expect("all five stones alike");
            *copies = 5;
        }
        debug_assert_eq!(p.hand[1], hand.iter().sum::<u8>());
        hand
    }

    fn empty() -> Self {
        let mut range = Self {
            possible: [false; EVENTS],
            low: [1.; EVENTS],
            high: [0.; EVENTS],
        };
        range.low[0] = 0.;
        range.high[0] = 1.;
        range
    }

    fn close(&mut self) {
        for j in 1..EVENTS {
            if !self.possible[j] {
                self.low[j] = 0.;
            }
        }
    }

    fn record(&mut self, event: usize, gain: f32) {
        self.possible[event] = true;
        self.low[event] = self.low[event].min(gain);
        self.high[event] = self.high[event].max(gain);
    }

    fn visit(&mut self, p: Position, hand: &mut [u8; 9], first: usize, table: &Table) {
        // Misses with the same effect need only be resolved once per node.
        let mut checked_death = false;
        for spell in first..=8 {
            if hand[spell] == 0 {
                if p.hp[1] > 1 {
                    self.possible[0] = true;
                }
                let damage = if spell == 1 { 3 } else { 1 };
                if !checked_death && p.hp[1] <= damage {
                    let mut q = p;
                    q.hp[1] = 0;
                    self.record(2, q.finish(table, 1, false, false)[0]);
                    checked_death = true;
                }
                continue;
            }
            hand[spell] -= 1;
            let dice = match spell {
                1 => 3,
                3 => (6 - p.hp[1]).clamp(1, 3),
                _ => 1,
            };
            for die in 1..=dice {
                let q = p.hit(1, spell, die);
                if q.hand[1] == 0 {
                    self.record(1, q.finish(table, 1, true, true)[0]);
                } else if q.hp[..4].contains(&0) {
                    self.record(knockout(q.hp), q.finish(table, 1, true, false)[0]);
                } else {
                    self.possible[0] = true; // stop after any hit
                    self.visit(q, hand, spell, table);
                }
            }
            hand[spell] += 1;
        }
    }

    pub fn expand(&self, base: &[f32; awareness::INPUT]) -> [f32; INPUT] {
        let mut y = [0.; INPUT];
        y[..awareness::INPUT].copy_from_slice(base);
        let z = &mut y[awareness::INPUT..];
        for j in 0..EVENTS {
            z[j] = f32::from(self.possible[j]);
            z[j + 10] = unit(self.low[j]);
            z[j + 20] = unit(self.high[j]);
        }
        z[30] = unit(z[1..10].iter().sum::<f32>() / 9.);
        z[31] = unit(self.high[1..].iter().copied().fold(0., f32::max));
        y
    }

    /// Secret gains and HP tiebreaks can give several payoffs for the same
    /// victims. Interpolate only inside the actual interval in that case.
    pub fn expected(&self, logits: &[f32; 24], continuation: f64) -> f64 {
        self.evaluate(&logits[5..15], &logits[15..24], continuation)
    }

    fn evaluate(&self, events: &[f32], shares: &[f32], continuation: f64) -> f64 {
        let mut top = f32::NEG_INFINITY;
        for (j, &logit) in events.iter().enumerate() {
            if self.possible[j] {
                top = top.max(logit);
            }
        }
        let mut total = 0.;
        let mut result = 0.;
        for (j, &logit) in events.iter().enumerate() {
            if !self.possible[j] {
                continue;
            }
            let mass = f64::from((logit - top).exp());
            let gain = if j == 0 {
                continuation
            } else {
                let v = 1. + (-shares[j - 1]).exp();
                f64::from(self.low[j] + (self.high[j] - self.low[j]) / v)
            };
            total += mass;
            result += mass * gain;
        }
        result / total
    }
}

impl Evaluator for Model {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, clues: &Clues) -> f64 {
        assert_eq!(n, 4);
        let range = Range::new(x, table);
        let raw = self.logits(&range.expand(&clues.expand(x, table)));
        range.expected(&raw, value::share(x, n, raw[..5].try_into().unwrap()))
    }
}

/// Split the next turn by the opponent's opening declaration. Conditional
/// on that declaration, success is known from their visible stones and
/// immediate payoffs can be integrated exactly, even for a dragon miss.
/// Surviving branches only admit the results reachable after this opening.
pub struct Replies {
    pub full: Range,
    pub later: [Range; 8],
    pub end: [f32; 8],
    pub payoff: [f32; 8],
}

pub const SPLIT: usize = INPUT + 96;
pub const MIXED: usize = population::ADAPTIVE + 96;
pub const OUTPUTS: usize = 5 + 8 + 8 * EVENTS + 9;
pub type Split = four::Endgame<SPLIT, OUTPUTS>;
pub type Mixed = four::Endgame<MIXED, OUTPUTS>;

impl Replies {
    pub fn new(x: &[f32; value::INPUT], table: &Table) -> Self {
        let p = four::position(x, 4);
        let mut hand = Range::stones(x, p);
        let mut full = Range::empty();
        let mut end = [0.; 8];
        let mut payoff = [0.; 8];
        let later = std::array::from_fn(|j| {
            let spell = j + 1;
            let hit = hand[spell] > 0;
            let dice = if spell == 1 || (hit && spell == 3) {
                3
            } else {
                1
            };
            let mut suffix = Range::empty();
            let mut ends = 0u8;
            for die in 1..=dice {
                let mut q = p;
                if hit {
                    q = p.hit(1, spell, die);
                } else {
                    q.hp[1] = q.hp[1].saturating_sub(die);
                }
                let empty = q.hand[1] == 0;
                if empty || q.hp[..4].contains(&0) {
                    let event = if empty {
                        1
                    } else if hit {
                        knockout(q.hp)
                    } else {
                        2
                    };
                    let v = q.finish(table, 1, hit, empty)[0];
                    full.record(event, v);
                    ends += 1;
                    payoff[j] += v / f32::from(dice);
                } else {
                    // A miss passes automatically. A hit permits stopping.
                    suffix.possible[0] = true;
                    if hit {
                        hand[spell] -= 1;
                        suffix.visit(q, &mut hand, spell, table);
                        hand[spell] += 1;
                    }
                }
            }
            end[j] = f32::from(ends) / f32::from(dice);
            for k in 0..EVENTS {
                if suffix.possible[k] {
                    full.record(k, suffix.low[k]);
                    full.record(k, suffix.high[k]);
                }
            }
            suffix.close();
            suffix
        });
        full.close();
        Self {
            full,
            later,
            end,
            payoff,
        }
    }

    pub fn extra(&self) -> [f32; 96] {
        let mut out = [0.; 96];
        out[..8].copy_from_slice(&self.end.map(unit));
        out[8..16].copy_from_slice(&self.payoff.map(unit));
        for (block, branch) in out[16..]
            .as_chunks_mut::<EVENTS>()
            .0
            .iter_mut()
            .zip(&self.later)
        {
            block.copy_from_slice(&branch.possible.map(f32::from));
        }
        out
    }

    pub fn expected(&self, raw: &[f32; OUTPUTS], continuation: f64) -> f64 {
        let first = &raw[5..13];
        let top = first.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut total = 0.;
        let mut scores = 0.;
        for (j, &logit) in first.iter().enumerate() {
            let p = f64::from((logit - top).exp());
            let mut v = f64::from(self.payoff[j]);
            if self.end[j] < 1. {
                let k = 13 + j * EVENTS;
                v += f64::from(1. - self.end[j])
                    * self.later[j].evaluate(&raw[k..k + EVENTS], &raw[93..], continuation);
            }
            total += p;
            scores += p * v;
        }
        scores / total
    }
}

impl Evaluator for Split {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, clues: &Clues) -> f64 {
        assert_eq!(n, 4);
        let r = Replies::new(x, table);
        let mut input = [0.; SPLIT];
        input[..INPUT].copy_from_slice(&r.full.expand(&clues.expand(x, table)));
        input[INPUT..].copy_from_slice(&r.extra());
        let raw = self.logits(&input);
        r.expected(&raw, value::share(x, n, raw[..5].try_into().unwrap()))
    }
}

impl Evaluator for Mixed {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, clues: &Clues) -> f64 {
        assert_eq!(n, 4);
        let r = Replies::new(x, table);
        let mut input = [0.; MIXED];
        input[..population::ADAPTIVE]
            .copy_from_slice(&population::adaptive(x, table, clues, &r.full));
        input[population::ADAPTIVE..].copy_from_slice(&r.extra());
        let raw = self.logits(&input);
        r.expected(&raw, value::share(x, n, raw[..5].try_into().unwrap()))
    }
}

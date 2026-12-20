//! Conditional evaluation of a handoff. We see what the next player holds
//! but not what they will choose. Predict that choice, integrate the exact
//! round-ending branches, and learn the value conditional on playing on.
use super::{
    awareness::{self, Clues},
    equity::Table,
    four,
    value::{self, Evaluator},
};

pub type Reply = four::Endgame<{ awareness::INPUT }, 13>;

#[derive(Default, Debug)]
pub struct Outcomes {
    /// Probability that this first spell ends the round, by spell number - 1.
    pub end: [f32; 8],
    /// Unconditional contribution from branches that end the round.
    pub gain: [f32; 8],
}

impl Outcomes {
    pub fn new(x: &[f32; value::INPUT], table: &Table) -> Self {
        let p = four::position(x, 4);
        let mut out = Self::default();
        for j in 0..8 {
            let spell = j + 1;
            let hit = x[16 + 40 + 24 + j] > 0.;
            let dice = if spell == 1 || (hit && spell == 3) {
                3
            } else {
                1
            };
            for die in 1..=dice {
                let mut q = p;
                if hit {
                    q = q.hit(1, spell, die);
                } else {
                    q.hp[1] = q.hp[1].saturating_sub(die);
                }
                let empty = q.hand[1] == 0;
                if empty || q.hp[..4].contains(&0) {
                    out.end[j] += 1. / f32::from(dice);
                    out.gain[j] += q.finish(table, 1, hit, empty)[0] / f32::from(dice);
                }
            }
        }
        out
    }

    pub fn expected(&self, logits: &[f32; 8], continuation: f64) -> f64 {
        let top = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut denom = 0.;
        let mut value = 0.;
        for (j, &v) in logits.iter().enumerate() {
            let mass = f64::from((v - top).exp());
            value += mass * (f64::from(self.gain[j]) + f64::from(1. - self.end[j]) * continuation);
            denom += mass;
        }
        value / denom
    }
}

impl Evaluator for Reply {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, clues: &Clues) -> f64 {
        assert_eq!(n, 4);
        let raw = self.logits(&clues.expand(x, table));
        let v = value::share(x, n, raw[..5].try_into().unwrap());
        Outcomes::new(x, table).expected(raw[5..].try_into().unwrap(), v)
    }
}

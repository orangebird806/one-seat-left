//! Win-share features just after a player has handed the turn to their neighbor.
//! The viewer always occupies row 0. Opponent hands are visible. The two features
//! describing each of our stones are expectations over the current posterior.
use super::{
    History,
    equity::{Position, Shares, Table},
    reader::unit,
};
use crate::belief::{Belief, Hand};
use magician_engine::Observation;
pub const INPUT: usize = 224;

#[derive(Clone, Copy, Default)]
pub struct Marginals {
    pub mean: [f32; 9],
    pub prob: [f32; 9],
}
impl Marginals {
    pub fn new(b: &Belief) -> Self {
        let mut m = Self::default();
        for h in &b.hypotheses {
            for s in 1..=8 {
                let v = h.hand[s] as f32;
                if v > 0. {
                    m.mean[s] += h.weight as f32 * v;
                    m.prob[s] += h.weight as f32;
                }
            }
        }
        m
    }
}

pub struct Context {
    pub x: [f32; INPUT],
    pub equity: Shares,
}

impl Context {
    pub fn new(o: &Observation, h: &History, table: &Table) -> Self {
        let me = o.viewer.unwrap();
        let pos = Position::new(o);
        let n = pos.n;
        let mut x = [0.; INPUT];
        let equity = table.start(n, pos.score, 1);
        x[n - 2] = 1.;
        x[4] = (n as f32 - 2.) / 3.;
        x[5] = pos.score[0] as f32 / 7.;
        x[6] = *pos.score[1..n].iter().max().unwrap() as f32 / 7.;
        x[7] = equity[0];
        for i in 0..n {
            let seat = (me + i) % n;
            let start = 16 + i * 40;
            x[start] = 1.;
            x[start + 4] = pos.score[i] as f32 / 7.;
            x[start + 5] = equity[i];
            if i > 0 {
                for &s in o.players[seat].hand.as_deref().unwrap() {
                    x[start + 16 + s as usize - 1] += 0.25;
                    x[start + 24 + s as usize - 1] = 1.;
                }
                for s in 1..=8 {
                    let draws = h.seats[seat].absent[s];
                    x[start + 32 + s - 1] = draws.min(4) as f32 / 4.;
                }
            }
        }
        Self { x, equity }
    }

    pub fn encode(
        &self,
        p: Position,
        u: Hand,
        marginals: Marginals,
        table: &Table,
    ) -> [f32; INPUT] {
        let mut x = self.x;
        let mut suicide = p;
        suicide.hp[0] = 0;
        x[8..16].copy_from_slice(&[
            p.deck as f32 / 12.,
            f32::from(p.deck == 0),
            f32::from(p.deck <= p.n as u8),
            p.slots as f32 / 4.,
            f32::from(p.slots > 0),
            p.finish(table, 0, true, true)[0],
            suicide.finish(table, 0, false, false)[0],
            *p.hp[1..p.n].iter().min().unwrap() as f32 / 6.,
        ]);
        for i in 0..p.n {
            let k = 16 + 40 * i;
            x[k + 1] = p.hp[i] as f32 / 6.;
            x[k + 2] = p.secret[i] as f32 / 4.;
            x[k + 3] = p.hand[i] as f32 / 5.;
            let secured = p.score[i] + p.secret[i];
            x[k + 6] = secured as f32 / 10.;
            x[k + 7] = f32::from(secured >= 7);
            x[k + 8] = f32::from(secured >= 5);
            for j in 0..4 {
                x[k + 9 + j] = f32::from(p.hp[i] as usize == j + 1);
            }
            x[k + 13] = f32::from(p.hand[i] <= 2);
            x[k + 14] = f32::from(p.hand[i] == 1);
            x[k + 15] = p.secret[i].min(1) as f32;
        }
        for s in 1..=8 {
            x[32 + s - 1] = marginals.mean[s] * 0.25;
            x[40 + s - 1] = marginals.prob[s];
            x[48 + s - 1] = u[s] as f32 / 6.;
            let outside = (p.deck + 4 - p.secret[0]).max(1) as f32;
            x[216 + s - 1] = (u[s] as f32 - marginals.mean[s]) / outside;
        }
        x.map(unit)
    }
}

use super::net::{self, Matrix};

pub struct Value {
    input: Matrix<INPUT, 128>,
    second: Matrix<128, 96>,
    third: Matrix<96, 64>,
    output: Matrix<64, 5>,
}
impl Value {
    pub fn load(mut bytes: &[u8]) -> Result<Self, String> {
        net::header(&mut bytes, 4)?;
        let net = Self {
            input: Matrix::read(&mut bytes)?,
            second: Matrix::read(&mut bytes)?,
            third: Matrix::read(&mut bytes)?,
            output: Matrix::read(&mut bytes)?,
        };
        if !bytes.is_empty() {
            return Err("Trailing value model bytes".into());
        }
        Ok(net)
    }
    pub fn logits(&self, x: &[f32; INPUT]) -> Shares {
        let a = self.input.linear(x);
        let b = self.second.relu_linear(&a);
        let c = self.third.relu_linear(&b);
        self.output.relu_linear(&c)
    }
    pub fn evaluate(&self, x: &[f32; INPUT], n: usize) -> f64 {
        share(x, n, self.logits(x))
    }
}

pub trait Evaluator: Sync {
    fn share(
        &self,
        x: &[f32; INPUT],
        n: usize,
        table: &Table,
        clues: &super::awareness::Clues,
    ) -> f64;
}

impl Evaluator for Value {
    fn share(&self, x: &[f32; INPUT], n: usize, _: &Table, _: &super::awareness::Clues) -> f64 {
        self.evaluate(x, n)
    }
}

pub(super) fn share(x: &[f32; INPUT], n: usize, logits: Shares) -> f64 {
    let top = logits[..n]
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    let mut denom = 0.;
    let mut own = 0.;
    for i in 0..n {
        let v = x[21 + i * 40].max(0.001) * (logits[i] - top).exp();
        denom += v;
        if i == 0 {
            own = v;
        }
    }
    f64::from(own / denom)
}

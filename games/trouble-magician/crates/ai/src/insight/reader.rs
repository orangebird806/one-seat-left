//! Input for P(opponent action | public history, hypothetical visible stones).
//! Training and runtime share this encoder. It deliberately omits the faces of
//! the actor's private secrets, even when recording that actor's own decisions.
use super::History;
use crate::belief::{Hand, choose};
use magician_engine::{Action, Observation};

pub const COMMON: usize = 48 + 8 * 12;
pub const BAG: usize = 8;
pub const INPUT: usize = COMMON + BAG * 8;
pub const STYLES: usize = 5;

pub struct Frame {
    pub common: [f32; COMMON],
    pub pool: Hand,
    pub total: u8,
    pub hand: u8,
    pub eligible: Hand,
    pub repeats: [f32; 9],
}

pub(crate) fn unit(v: f32) -> f32 {
    (255. * v.clamp(0., 1.)).round() / 255.
}

impl Frame {
    pub fn new(o: &Observation, actor: usize, history: &History) -> Self {
        let me = o.viewer.unwrap();
        let n = o.players.len();
        let a = &o.players[actor];
        let seat = &history.seats[actor];
        let left = (actor + 1) % n;
        let right = (actor + n - 1) % n;
        let stop = if actor == me {
            o.legal_actions.contains(&Action::Stop)
        } else {
            o.last_transition.as_ref().is_some_and(|t| {
                t.player == actor
                    && (t.success == Some(true) || matches!(t.action, Action::TakeSecret { .. }))
            })
        };
        let mut pool: Hand = std::array::from_fn(|s| (s as u8).saturating_sub(o.board[s]));
        for (i, p) in o.players.iter().enumerate() {
            if i != me && i != actor {
                for &s in p.hand.as_deref().unwrap_or_default() {
                    pool[s as usize] -= 1;
                }
            }
        }
        let total = pool.iter().sum::<u8>()
            - if me != actor {
                o.players[me].hand_count
            } else {
                0
            };
        let mut x = [0.; COMMON];
        let hand = a.hand_count;
        let hp = a.hp as f32;
        x[..20].copy_from_slice(&[
            (n as f32 - 2.) / 3.,
            f32::from(n == 2),
            f32::from(n == 3),
            f32::from(n == 4),
            f32::from(stop),
            (o.minimum - 1) as f32 / 7.,
            hp / 6.,
            hand as f32 / 5.,
            f32::from(hand == 1),
            f32::from(hand == 2),
            f32::from(hand == 5),
            a.score as f32 / 8.,
            a.secret_count as f32 / 3.,
            o.secret_slots.len() as f32 / 4.,
            f32::from(!o.secret_slots.is_empty()),
            o.deck_count as f32 / 12.,
            total as f32 / 21.,
            seat.turns as f32 / 6.,
            seat.draws as f32 / 8.,
            f32::from(seat.turns == 0),
        ]);
        for i in 0..6 {
            x[20 + i] = f32::from(a.hp as usize == i + 1);
        }
        for (j, i) in [left, right, (actor + 2) % n, (actor + 3) % n]
            .into_iter()
            .enumerate()
        {
            if j >= 2 && n <= j + 2 {
                continue;
            }
            let p = &o.players[i];
            x[26 + j * 5..31 + j * 5].copy_from_slice(&[
                p.hp as f32 / 6.,
                f32::from(p.hp == 1),
                p.score as f32 / 8.,
                p.secret_count as f32 / 3.,
                p.hand_count as f32 / 5.,
            ]);
        }
        x[46] = f32::from(o.deck_count == 0);
        x[47] = f32::from(a.score + a.secret_count as u32 >= 5);
        let mut eligible = [0; 9];
        let mut repeats = [0.; 9];
        for s in 1..=8 {
            let mut lethal: f32 = 0.;
            let mut damage = 0.;
            for (i, p) in o.players.iter().enumerate() {
                if actor == i {
                    continue;
                }
                if match s {
                    1 | 2 => true,
                    5 => i == left || i == right,
                    6 => i == left,
                    7 => i == right,
                    _ => false,
                } {
                    damage += (1. + p.score as f32 * 0.1) * if s == 1 { 2. } else { 1. };
                    lethal = lethal.max(if s == 1 {
                        (4. - p.hp as f32).max(0.) / 3.
                    } else {
                        f32::from(p.hp == 1)
                    });
                }
            }
            let healing: f32 = match s {
                2 | 8 => 1.,
                3 => 2.,
                _ => 0.,
            };
            eligible[s] = hand.min(seat.absent[s]);
            repeats[s] = if seat.used[s] == 255 {
                0.
            } else {
                1. / (1. + 0.5 * seat.used[s] as f32)
            };
            let i = 48 + (s - 1) * 12;
            x[i..i + 12].copy_from_slice(&[
                f32::from(s >= o.minimum as usize),
                lethal,
                damage / 5.,
                healing.min(6. - hp) / 2.,
                seat.played[s] as f32 / 3.,
                seat.combo[s] as f32 / 2.,
                repeats[s],
                f32::from(seat.absent[s] == 0),
                eligible[s] as f32 / hand.max(1) as f32,
                seat.signals[s] as f32 / 4.,
                seat.recent[s] as f32 / 2.,
                f32::from(s == 4 && !o.secret_slots.is_empty()),
            ]);
        }
        Self {
            common: x.map(unit),
            pool,
            total,
            hand,
            eligible,
            repeats,
        }
    }

    /// Only this small part of the input changes between hand hypotheses.
    pub fn card(&self, s: usize, held: u8) -> [f32; BAG] {
        let count = self.pool[s] - held;
        let n = self.total;
        let p = |k: u8| {
            if count == 0 || k == 0 {
                return 0.;
            }
            (1. - choose(n - count, k) / choose(n, k)) as f32
        };
        let prior = p(self.hand);
        let possible = p(self.eligible[s]);
        let adjusted = possible / (1. + (1. - possible) * self.repeats[s]);
        let many = if count > 1 && self.hand > 1 {
            prior - (count as f64 * choose(n - count, self.hand - 1) / choose(n, self.hand)) as f32
        } else {
            0.
        };
        [
            count as f32 / 6.,
            f32::from(count == 0),
            f32::from(count == 1),
            prior,
            possible,
            adjusted,
            many,
            f32::from(self.eligible[s] > 0 && count > 0),
        ]
        .map(unit)
    }

    pub fn encode(&self, hypothesis: &Hand) -> [f32; INPUT] {
        let mut x = [0.; INPUT];
        x[..COMMON].copy_from_slice(&self.common);
        for (s, &c) in hypothesis.iter().enumerate().skip(1) {
            let i = COMMON + (s - 1) * BAG;
            x[i..i + BAG].copy_from_slice(&self.card(s, c));
        }
        x
    }
}

use super::net::{self, Matrix};
use crate::belief::Belief;
use crate::policy::action_id;
use serde::{Deserialize, Serialize};

const WIDTH: usize = 128;
const OUTPUT: usize = STYLES * 9;
pub struct Reader {
    input: Matrix<INPUT, WIDTH>,
    second: Matrix<WIDTH, 96>,
    third: Matrix<96, 64>,
    logits: Matrix<64, OUTPUT>,
}

impl Reader {
    pub fn load(mut bytes: &[u8]) -> Result<Self, String> {
        net::header(&mut bytes, 4)?;
        let r = Self {
            input: Matrix::read(&mut bytes)?,
            second: Matrix::read(&mut bytes)?,
            third: Matrix::read(&mut bytes)?,
            logits: Matrix::read(&mut bytes)?,
        };
        if !bytes.is_empty() {
            return Err("Trailing model bytes".into());
        }
        Ok(r)
    }

    #[inline]
    fn finish(&self, hidden: &[f32; WIDTH]) -> [f32; OUTPUT] {
        let y = self.second.relu_linear(hidden);
        let z = self.third.relu_linear(&y);
        self.logits.relu_linear(&z)
    }

    pub fn predict(&self, x: &[f32; INPUT]) -> [f32; OUTPUT] {
        self.finish(&self.input.linear(x))
    }

    /// Factor the first layer into one shared context and one contribution
    /// per spell and hypothesized multiplicity, independent of the other spells.
    fn prepare(&self, f: &Frame) -> Projection {
        let mut base = self.input.bias;
        for (&v, row) in f.common.iter().zip(&self.input.rows) {
            if v != 0. {
                net::add(&mut base, row, v);
            }
        }
        let mut table = [[[0.; WIDTH]; 6]; 8];
        for s in 1..=8 {
            let minimum = f.pool[s].saturating_sub(f.total);
            for held in minimum..=5.min(f.pool[s]) {
                let i = COMMON + (s - 1) * BAG;
                let mut sum = [0.; WIDTH];
                for (&v, row) in f.card(s, held).iter().zip(&self.input.rows[i..]) {
                    if v != 0. {
                        net::add(&mut sum, row, v);
                    }
                }
                if held == minimum {
                    net::add(&mut base, &sum, 1.);
                } else {
                    net::add(&mut sum, &table[s - 1][minimum as usize], -1.);
                }
                table[s - 1][held as usize] = sum;
            }
            table[s - 1][minimum as usize] = [0.; WIDTH];
        }
        Projection { base, table }
    }
}

struct Projection {
    base: [f32; WIDTH],
    table: [[[f32; WIDTH]; 6]; 8],
}

impl Projection {
    #[inline]
    fn evaluate(&self, h: &Hand) -> [f32; WIDTH] {
        let mut sum = self.base;
        for s in 1..=8 {
            if h[s] > 0 {
                net::add(&mut sum, &self.table[s - 1][h[s] as usize], 1.);
            }
        }
        sum
    }
}

#[derive(Clone, Copy)]
pub struct Options {
    pub power: f64,
    pub noise: f64,
    pub adaptation: f64,
    pub prior: [f64; STYLES],
}

impl Default for Options {
    fn default() -> Self {
        Self {
            power: 0.85,
            noise: 0.05,
            adaptation: 0.75,
            prior: [0.34, 0.2, 0.12, 0.22, 0.12],
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Memory {
    pub history: History,
    pub previous: Option<Observation>,
    pub styles: [[f64; STYLES]; 5],
    pub evidence: u64,
}

impl Memory {
    /// Fuse the observed action before conditioning on any public draws.
    /// The hypothesis is our possible hand, as the other player would see it.
    pub fn observe(
        &mut self,
        b: &mut Belief,
        after: &Observation,
        model: &Reader,
        options: &Options,
    ) {
        if let Some(before) = self.previous.as_ref() {
            if after.sequence <= before.sequence && after.round == before.round {
                return;
            }
            if let Some(t) = after.last_transition.as_ref().filter(|t| {
                before.sequence.checked_add(1) == Some(after.sequence)
                    && b.sequence == before.sequence
                    && b.seat == after.viewer.unwrap()
                    && before.viewer == after.viewer
                    && before.round == after.round
                    && t.sequence == after.sequence
                    && t.player != b.seat
                    && t.player == before.turn
                    && before.players.len() == after.players.len()
                    && before.phase == magician_engine::Phase::Playing
                    && matches!(t.action, Action::Cast { .. } | Action::Stop)
            }) {
                let actor = t.player;
                let id = action_id(&t.action);
                let f = Frame::new(before, actor, &self.history);
                let minimum = before.minimum as usize;
                let stop = f.common[4] > 0.;
                if (id >= minimum && id <= 8) || (id == 0 && stop) {
                    let mix = &mut self.styles[actor];
                    if mix.iter().sum::<f64>() == 0. {
                        *mix = options.prior;
                    }
                    let mut evidence = [0.; STYLES];
                    let fallback = 1. / (9 - minimum + usize::from(stop)) as f64;
                    let cache = model.prepare(&f);
                    for h in &mut b.hypotheses {
                        let logits = model.finish(&cache.evaluate(&h.hand));
                        let mut like = 0.;
                        for (i, head) in logits.as_chunks::<9>().0.iter().enumerate() {
                            let mut best = if stop { head[0] } else { f32::NEG_INFINITY };
                            for &l in &head[minimum..] {
                                best = best.max(l);
                            }
                            let mut denom = if stop { (head[0] - best).exp() } else { 0. };
                            for &l in &head[minimum..] {
                                denom += (l - best).exp();
                            }
                            let prob = f64::from((head[id] - best).exp() / denom);
                            let robust = prob * (1. - options.noise) + fallback * options.noise;
                            like += mix[i] * robust;
                            evidence[i] += h.weight * robust;
                        }
                        h.weight *= like.powf(options.power);
                    }
                    // Retain non-zero mass for human players and unfamiliar policies.
                    let total: f64 = (0..STYLES)
                        .map(|i| mix[i] * evidence[i].powf(options.adaptation))
                        .sum();
                    for i in 0..STYLES {
                        mix[i] = 0.994 * mix[i] * evidence[i].powf(options.adaptation) / total
                            + 0.006 * options.prior[i];
                    }
                    // Belief::update will normalize after conditioning on any draws.
                    self.evidence += 1;
                }
            }
        }
        self.history.update(after);
        let mut frame = after.clone();
        frame.events = vec![];
        self.previous = Some(frame);
    }

    pub fn init(&mut self, o: &Observation) {
        self.history.update(o);
        let mut frame = o.clone();
        frame.events = vec![];
        self.previous = Some(frame);
    }
}

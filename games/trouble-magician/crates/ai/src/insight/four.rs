//! Seat-specific handoff evaluation, first specialized for four players.
//! All features come from the same observation-based handoff representation as
//! the general model, so the training code can also expand older replays.
use super::{
    equity::{Position, Table},
    net::{self, Matrix},
    reader::unit,
    value::{self, Evaluator},
};

pub const INPUT: usize = 224 + 4 * 48;
pub const WIDE: usize = 224 + 5 * 48 + 48;

/// A four-player score includes both who will reach eight and how a round ends.
/// Compute the viewer's stakes if any particular seat clears or miscasts. For
/// each visible attack also encode whether it can finish the round *now*.
pub fn expand(x: &[f32; value::INPUT], table: &Table) -> [f32; INPUT] {
    encode(x, 4, table)
}

pub fn expand_all(x: &[f32; value::INPUT], n: usize, table: &Table) -> [f32; WIDE] {
    encode(x, n, table)
}

fn count(v: f32, scale: f32) -> u8 {
    (v * scale).round() as u8
}

pub(super) fn position(x: &[f32; value::INPUT], n: usize) -> Position {
    let mut p = Position {
        n,
        slots: count(x[11], 4.),
        deck: count(x[8], 12.),
        ..Default::default()
    };
    for i in 0..n {
        let k = 16 + 40 * i;
        p.hand[i] = count(x[k + 3], 5.);
        p.hp[i] = count(x[k + 1], 6.);
        p.secret[i] = count(x[k + 2], 4.);
        p.score[i] = count(x[k + 4], 7.);
    }
    p
}

fn encode<const D: usize>(x: &[f32; value::INPUT], n: usize, table: &Table) -> [f32; D] {
    let mut y = [0.; D];
    y[..224].copy_from_slice(x);
    let p = position(x, n);
    let mut danger = [0.; 5];
    let mut direct_wins = 0f32;
    let mut breaks = 0f32;
    let mut safe = 1f32;
    let mut threat_turn = 1f32;
    for i in 0..n {
        let z = 224 + 48 * i;
        let k = 16 + 40 * i;
        let mut failed = p;
        failed.hp[i] = 0;
        let backfire = failed.finish(table, i, false, false);
        let clear = p.finish(table, i, true, true);
        let gain = p.score[i] + p.secret[i];
        let mut direct = 0.0f32;
        let mut force = 0.0f32;
        let mut best = 0.0f32;
        let mut pressure = 0.0f32;
        let mut kill = 0.0f32;
        let mut clear_hits = 0.0f32;
        let mut cross = 0.0f32;
        let mut max_likely = 0.0f32;
        let mut attacks = 0.0f32;
        let mut potions = 0.0f32;
        let mut pressure_on_others = 0.0f32;
        let mut ko_loss = 0.0f32;
        let mut ko_win = 0.0f32;
        let mut win_delta = 0.0f32;
        let mut loss_delta = 0.0f32;
        let mut prior_choice = 0.0f32;
        for j in 0..8 {
            let spell = j + 1;
            let has = x[k + 24 + j];
            let can_hit = match spell {
                1 | 2 => true,
                5 => i == 1 || i == n - 1,
                6 => i == n - 1,
                7 => i == 1,
                _ => false,
            };
            // Estimate how readily the opponent can guess this visible stone.
            // Their own secrets are private. Use only expected unknown counts.
            let bag = (p.deck + 4 - p.secret[i] + p.hand[i]) as f32;
            let outside = x[216 + j] * f32::from(p.deck + 4 - p.secret[i]);
            let copies = x[k + 16 + j] * 4. + outside;
            let prior = if i == 0 {
                has
            } else {
                let k = p.hand[i].min(count(x[k + 32 + j], 4.));
                let mut absent = 1.;
                for draw in 0..k {
                    absent *= (1. - copies / (bag - f32::from(draw))).max(0.);
                }
                1. - absent
            };
            let joint = if i == 0 { has } else { has * prior };
            max_likely = max_likely.max(joint);
            let mut ends = 0.;
            let mut threat = 0.;
            let mut benefit = 0.;
            if has > 0. && p.hand[i] > 0 {
                let dice = if spell == 1 { 3 } else { 1 };
                for die in 1..=dice {
                    let hit = p.hit(i, spell, die);
                    if hit.hand[i] == 0 || hit.hp[..n].contains(&0) {
                        let share = hit.finish(table, i, true, hit.hand[i] == 0);
                        ends += 1. / f32::from(dice);
                        threat += share[0] / f32::from(dice);
                        benefit += share[i] / f32::from(dice);
                        best = best.max(share[i]);
                        if share[i] >= 0.999 {
                            force = force.max(joint);
                        }
                        if hit.hp[0] == 0 {
                            direct = direct.max(joint);
                        }
                    }
                }
            }
            if D == WIDE {
                let stake = joint * (threat - ends * x[21]);
                win_delta = win_delta.max(stake);
                loss_delta = loss_delta.max(-stake);
                ko_loss = ko_loss.max(joint * (ends - threat));
                ko_win = ko_win.max(joint * benefit);
                if spell == 2 || spell == 3 || spell == 8 {
                    potions = potions.max(joint);
                }
                if spell <= 2 || (5..=7).contains(&spell) {
                    if can_hit && i != 0 {
                        attacks += joint;
                    } else {
                        pressure_on_others = pressure_on_others.max(joint);
                    }
                }
                if prior > prior_choice {
                    prior_choice = prior;
                }
            }
            let idx = z + 16 + 4 * j;
            y[idx..idx + 4].copy_from_slice(&[prior, joint, has * ends, joint * threat]);
            if can_hit && i != 0 {
                pressure = pressure.max(joint);
            }
            if spell == 1 || spell == 2 {
                cross = cross.max(joint);
            }
            kill = kill.max(joint * ends);
            clear_hits += joint;
        }
        if D == WIDE {
            // Continuous effects on *our* match share if this seat strikes
            // first. These can have opposite signs near a tied finish.
            let start = 464 + i * 8;
            y[start..start + 8].copy_from_slice(&[
                ko_win,
                ko_loss,
                win_delta,
                loss_delta,
                attacks / 3.,
                potions,
                pressure_on_others,
                (prior_choice - max_likely).max(0.),
            ]);
            if i != 0 {
                direct_wins += threat_turn * force;
                breaks += threat_turn * kill;
                threat_turn *= 1. - kill;
                safe *= 1. - pressure;
            }
        }
        danger[i] = pressure;
        y[z..z + 16].copy_from_slice(&[
            clear[0],
            clear[i],
            backfire[0],
            backfire[i],
            f32::from(gain >= 7),
            f32::from(gain >= 5),
            f32::from(gain >= 8),
            f32::from(p.hp[i] <= 1),
            max_likely,
            direct,
            force,
            best,
            pressure,
            kill,
            clear_hits / f32::from(p.hand[i].max(1)),
            cross,
        ]);
    }
    let total = danger.iter().sum::<f32>();
    let combined = [
        total / (n - 1) as f32,
        total / f32::from(p.hp[0].max(1)),
        f32::from(total >= f32::from(p.hp[0])),
        danger[1..n].iter().copied().fold(0., f32::max),
    ];
    if D == WIDE {
        y[504..508].copy_from_slice(&combined);
        y[508..512].copy_from_slice(&[direct_wins, breaks, safe, threat_turn]);
    } else {
        // Four-player model: reuse only inactive row 4's card features.
        y[192..196].copy_from_slice(&combined.map(unit));
    }
    for v in &mut y[224..] {
        *v = unit(*v);
    }
    y
}

pub type Four = Endgame<INPUT>;
pub type All = Endgame<WIDE>;

pub struct Endgame<const D: usize, const OUT: usize = 5> {
    input: Matrix<D, 160>,
    second: Matrix<160, 128>,
    third: Matrix<128, 80>,
    output: Matrix<80, OUT>,
}
impl<const D: usize, const OUT: usize> Endgame<D, OUT> {
    pub fn load(mut bytes: &[u8]) -> Result<Self, String> {
        net::header(&mut bytes, 4)?;
        let net = Self {
            input: Matrix::read(&mut bytes)?,
            second: Matrix::read(&mut bytes)?,
            third: Matrix::read(&mut bytes)?,
            output: Matrix::read(&mut bytes)?,
        };
        if !bytes.is_empty() {
            return Err("Trailing endgame value model bytes".into());
        }
        Ok(net)
    }
    pub fn logits(&self, x: &[f32; D]) -> [f32; OUT] {
        let a = self.input.linear(x);
        let b = self.second.relu_linear(&a);
        let c = self.third.relu_linear(&b);
        self.output.relu_linear(&c)
    }
}
impl Evaluator for Four {
    fn share(
        &self,
        x: &[f32; value::INPUT],
        n: usize,
        table: &Table,
        _: &super::awareness::Clues,
    ) -> f64 {
        assert_eq!(n, 4);
        value::share(x, n, self.logits(&expand(x, table)))
    }
}
impl Evaluator for All {
    fn share(
        &self,
        x: &[f32; value::INPUT],
        n: usize,
        table: &Table,
        _: &super::awareness::Clues,
    ) -> f64 {
        value::share(x, n, self.logits(&expand_all(x, n, table)))
    }
}

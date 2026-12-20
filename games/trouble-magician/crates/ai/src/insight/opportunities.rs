//! What a speaker saw earlier in this round, including chances to close
//! the round that an opponent passed up. All fields are public. The same
//! encoding works for every possible hand, so compute it once per action.
use super::reader::unit;
use magician_engine::{Action, Observation, Phase};
use serde::{Deserialize, Serialize};

const EVENTS: usize = 8;
const WIDTH: usize = 20;
pub const EXTRA: usize = EVENTS * WIDTH + 8 * 12;

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Choice {
    player: usize,
    hp: u8,
    hand: u8,
    minimum: u8,
    stop: bool,
    point: bool,
    finish: u8,
    strong: u8,
    action: u8,
    hit: bool,
    drawn: u8,
}

impl Choice {
    fn new(o: &Observation) -> Self {
        let n = o.players.len();
        let i = o.turn;
        let actor = &o.players[i];
        let low = o
            .players
            .iter()
            .enumerate()
            .filter_map(|(j, p)| (j != i).then_some(p.hp))
            .min()
            .unwrap_or(6);
        let left = o.players[(i + 1) % n].hp;
        let right = o.players[(i + n - 1) % n].hp;
        let mut finish = 0;
        let mut strong = 0;
        for s in o.minimum..=8 {
            let hp = match s {
                1 | 2 => low,
                5 => left.min(right),
                6 => left,
                7 => right,
                _ => 6,
            };
            let mask = 1 << (s - 1);
            if actor.hand_count == 1 || hp == 1 {
                finish |= mask;
                strong |= mask;
            } else if s == 1 && hp <= 3 {
                finish |= mask;
            }
        }
        Self {
            player: i,
            hp: actor.hp,
            hand: actor.hand_count,
            minimum: o.minimum,
            // A successful spell or choosing a secret makes stopping legal.
            // Legal actions on a different player's observation are empty.
            stop: o.last_transition.as_ref().is_some_and(|t| {
                t.player == i
                    && (t.success == Some(true) || matches!(t.action, Action::TakeSecret { .. }))
            }),
            point: actor.score + actor.secret_count as u32 >= 5,
            finish,
            strong,
            action: 0,
            hit: false,
            drawn: 0,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Record {
    last: Option<Choice>,
    past: Vec<Choice>,
}

impl Record {
    pub fn update(&mut self, o: &Observation, fresh: bool) {
        if fresh {
            self.past.clear();
        } else if let Some(mut prev) = self.last
            && let Some(t) = o.last_transition.as_ref()
            && t.sequence == o.sequence
            && t.player == prev.player
            && matches!(t.action, Action::Cast { spell: 1..=8 } | Action::Stop)
        {
            if let Action::Cast { spell } = t.action {
                prev.action = spell;
                prev.hit = t.success == Some(true);
            }
            prev.drawn = o.players[prev.player].hand_count.saturating_sub(prev.hand);
            if self.past.len() == EVENTS {
                self.past.remove(0);
            }
            self.past.push(prev);
        }
        self.last = (o.phase == Phase::Playing).then(|| Choice::new(o));
    }

    pub fn encode(&self, actor: usize, n: usize) -> [f32; EXTRA] {
        let mut x = [0.; EXTRA];
        let mut fresh = true;
        let mut weight = 1.;
        for (age, e) in self.past.iter().rev().enumerate() {
            let k = age * WIDTH;
            x[k + e.action as usize] = 1.;
            let distance = (e.player + n - actor) % n;
            x[k + 9 + distance] = 1.;
            x[k + 14..k + WIDTH].copy_from_slice(&[
                f32::from(e.hit),
                f32::from(e.stop),
                f32::from(e.minimum) / 8.,
                f32::from(e.point),
                f32::from(e.hp) / 6.,
                f32::from(e.hand) / 5.,
            ]);
            if e.player == actor {
                fresh &= e.drawn == 0;
            } else {
                for s in e.minimum..=8 {
                    let j = EVENTS * WIDTH + (s as usize - 1) * 12;
                    let bit = 1 << (s - 1);
                    let could_end = e.finish & bit != 0;
                    let certain = e.strong & bit != 0;
                    let index = if s == e.action {
                        [
                            true,
                            !e.stop,
                            !e.hit,
                            could_end,
                            e.point && could_end,
                            fresh,
                            false,
                            false,
                            false,
                            false,
                            false,
                            false,
                        ]
                    } else {
                        [
                            false,
                            false,
                            false,
                            false,
                            false,
                            false,
                            e.action == 0,
                            e.action > s,
                            could_end,
                            certain,
                            could_end && e.point,
                            could_end && fresh,
                        ]
                    };
                    for (v, active) in x[j..j + 12].iter_mut().zip(index) {
                        if active {
                            *v = f32::max(*v, weight);
                        }
                    }
                }
            }
            weight *= 0.82;
        }
        x.map(unit)
    }
}

//! Public traces and private-information asymmetry when passing the turn.
//! The viewer sees their collected secrets. The next player knows only how
//! many they collected, so their expected unknown bag must include them.
use super::{
    History,
    equity::Table,
    four,
    reader::unit,
    value::{self, Evaluator},
};
use crate::belief::Hand;
use magician_engine::{Action, Observation};

pub const INPUT: usize = four::INPUT + 4 * 8 * 8;
pub type Aware = four::Endgame<INPUT>;
pub const WIDE: usize = four::WIDE + 5 * 8 * 8;
pub type Multi = four::Endgame<WIDE>;

#[derive(Default, Clone, Copy)]
struct Other {
    recent: Hand,
    first: Hand,
    failed: Hand,
    played: Hand,
    since: Hand,
}

#[derive(Default, Clone, Copy)]
pub struct Clues {
    played: Hand,
    board: Hand,
    seen: Hand,
    last_miss: usize,
    opening: bool,
    others: [Other; 4],
}

impl Clues {
    pub fn new(o: &Observation, h: &History) -> Self {
        let mut c = Self::default();
        let me = o.viewer.unwrap();
        c.played = h.seats[me].played;
        c.opening = h.seats[me].combo.iter().all(|n| *n == 0);
        c.board = o.board;
        for &s in o.players[me].secrets.as_deref().unwrap_or_default() {
            c.reveal(s as usize);
        }
        if let Some(t) = o
            .last_transition
            .as_ref()
            .filter(|t| t.player == me && t.success == Some(false))
            && let Action::Cast { spell } = t.action
        {
            c.last_miss = spell as usize;
        }
        let n = o.players.len();
        for (i, other) in c.others[..n - 1].iter_mut().enumerate() {
            let prev = &h.seats[(me + i + 1) % n];
            *other = Other {
                recent: prev.recent,
                first: prev.recent_first,
                failed: prev.failed,
                played: prev.played,
                since: prev.used,
            };
        }
        c
    }

    pub(super) fn reveal(&mut self, s: usize) {
        self.seen[s] += 1;
    }

    pub(super) fn cast(mut self, s: usize, hit: bool) -> Self {
        if hit {
            self.board[s] += 1;
            self.played[s] += 1;
        }
        self.last_miss = if hit { 0 } else { s };
        for other in &mut self.others {
            other.recent[s] += 1;
            other.first[s] += u8::from(self.opening);
            other.failed[s] += u8::from(!hit);
        }
        self.opening = false;
        self
    }

    /// Teaching-only intervention on the first cast. Keep the actual
    /// public stones, effects, posterior and every subsequent utterance.
    /// The two independent switches concern only the handoff model.
    pub(super) fn probe(mut self, before: Self, mute: bool, unmark: bool) -> Self {
        if mute {
            self.others = before.others;
        }
        if unmark {
            self.last_miss = 0;
        }
        self
    }

    /// Teaching only. Recompute the reaction estimates for a subset of
    /// listeners. The caller restores the raw public counters afterwards.
    /// Bit zero is the next seat. All visible board changes are retained.
    pub(super) fn listeners(mut self, before: Self, reacting: usize) -> Self {
        for (j, other) in self.others.iter_mut().enumerate() {
            if reacting & (1 << j) == 0 {
                *other = before.others[j];
            }
        }
        self
    }

    pub fn expand(&self, x: &[f32; value::INPUT], table: &Table) -> [f32; INPUT] {
        self.encode(x, 4, &four::expand(x, table))
    }

    pub fn expand_all(&self, x: &[f32; value::INPUT], n: usize, table: &Table) -> [f32; WIDE] {
        self.encode(x, n, &four::expand_all(x, n, table))
    }

    fn encode<const D: usize>(
        &self,
        x: &[f32; value::INPUT],
        players: usize,
        base: &[f32],
    ) -> [f32; D] {
        let mut y = [0.; D];
        let head = base.len();
        y[..head].copy_from_slice(base);
        self.write(x, players, &mut y[head..], |_, _, q| q);
        y
    }

    /// Notebook only. Rebuild the awareness block with user-specified
    /// guesses for a single spell. This also updates joint pressure, risk
    /// and likelihood before rounding, exactly as in a regular encoding.
    pub(super) fn reprice(
        &self,
        x: &[f32; value::INPUT],
        players: usize,
        spell: usize,
        replace: &[Option<f32>; 4],
        row: &mut [f32],
    ) {
        let block = if players == 4 {
            four::INPUT..INPUT
        } else {
            four::WIDE..WIDE
        };
        self.write(x, players, &mut row[block], |i, s, q| {
            if s == spell {
                replace[i].unwrap_or(q)
            } else {
                q
            }
        });
    }

    fn write(
        &self,
        x: &[f32; value::INPUT],
        players: usize,
        y: &mut [f32],
        reaction: impl Fn(usize, usize, f32) -> f32,
    ) {
        let deck = (x[8] * 12.).round();
        let known = self.seen.iter().sum::<u8>() as f32;
        for s in 1..=8 {
            let exposed = x[215 + s];
            let mut pressure = 0.0f32;
            let mut risk = 0.0f32;
            let mut likelihood = 0.0f32;
            for (i, b) in self.others[..players - 1].iter().enumerate() {
                let k = 16 + (i + 1) * 40;
                let private = (x[k + 2] * 4.).round();
                let hand = (x[k + 3] * 5.).round();
                let n = (x[k + 15 + s] * 4.).round();
                let can_hold = (x[k + 31 + s] * 4.).round();
                let fresh = (b.since[s] as f32).min(5.);
                // The speaker has access to their secrets, whose faces we
                // integrate as an exchangeable sample from the outside bag.
                let bag = deck + 4. - private + hand;
                let copies =
                    n + f32::from(self.seen[s]) + exposed * (deck + 4. - known - private).max(0.);
                let mut absent = 1.;
                let draws = if can_hold >= 4. {
                    hand
                } else {
                    can_hold.min(hand)
                };
                for j in 0..draws as u8 {
                    absent *= (1. - copies / (bag - f32::from(j))).max(0.);
                }
                let p = 1. - absent;
                // These are soft cues for the learned model, not hard filters.
                let count = f32::from(b.recent[s]) + f32::from(b.first[s]);
                let suppress = 0.7 * f32::from(b.played[s]) / (1. + fresh)
                    + (count + 0.25 * f32::from(b.failed[s])) / copies.max(1.);
                let q = reaction(i, s, p / (1. + (1. - p) * suppress));
                let danger = match s {
                    1 | 2 => true,
                    5 => i == 0 || i == players - 2,
                    6 => i == players - 2,
                    7 => i == 0,
                    _ => false,
                };
                if n > 0. {
                    if danger {
                        pressure = pressure.max(q);
                    }
                    risk += q;
                    likelihood = likelihood.max(q);
                }
                let at = (i + 1) * 64 + (s - 1) * 8;
                y[at..at + 8].copy_from_slice(&[
                    f32::from(b.recent[s]) / 3.,
                    f32::from(b.first[s]) / 2.,
                    f32::from(b.failed[s]) / 3.,
                    f32::from(b.played[s]) / 3.,
                    fresh / 5.,
                    p,
                    q,
                    q * f32::from(n > 0.),
                ]);
            }
            let a = (s - 1) * 8;
            y[a..a + 8].copy_from_slice(&[
                f32::from(self.board[s]) / s as f32,
                f32::from(self.played[s]) / 3.,
                f32::from(self.seen[s]) / 3.,
                f32::from(self.seen[s] > 0),
                f32::from(s == self.last_miss),
                pressure,
                risk / (players - 1) as f32,
                likelihood,
            ]);
        }
        for z in y {
            *z = unit(*z);
        }
    }
}

impl Evaluator for Aware {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, c: &Clues) -> f64 {
        assert_eq!(n, 4);
        value::share(x, n, self.logits(&c.expand(x, table)))
    }
}

impl Evaluator for Multi {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, c: &Clues) -> f64 {
        value::share(x, n, self.logits(&c.expand_all(x, n, table)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        belief::Belief,
        insight::{
            equity::Position,
            value::{Context, Marginals},
        },
        rng::Rng,
    };
    use magician_engine::{Game, Phase};

    #[test]
    fn alternate_guesses_change_only_their_spell_and_its_aggregates() {
        let table = super::super::equity_table();
        let guesses = [0.25, 0.73, 0.91, 0.67];
        for players in 2..=5 {
            let mut x = [0.; value::INPUT];
            x[8] = 0.5;
            let spell = 5;
            for i in 0..players - 1 {
                let k = 16 + 40 * (i + 1);
                // For five seats the third listener does not have a bolt.
                x[k + 15 + spell] = if players == 5 && i == 2 { 0. } else { 0.25 };
                x[k + 3] = 1.;
                x[k + 31 + spell] = 1.;
            }
            let clues = Clues::default().cast(spell, false);
            let head = if players == 4 {
                four::INPUT
            } else {
                four::WIDE
            };
            let mut row = if players == 4 {
                clues.expand(&x, table).to_vec()
            } else {
                clues.expand_all(&x, players, table).to_vec()
            };
            row.extend_from_slice(&[0.125, 0.625]);
            let original = row.clone();
            clues.reprice(&x, players, spell, &[None; 4], &mut row);
            assert_eq!(row, original);

            let mut expected = original.clone();
            let mut risk = 0.;
            let mut danger = 0.0f32;
            let mut peak = 0.0f32;
            let at = head + (spell - 1) * 8;
            for (i, &v) in guesses.iter().take(players - 1).enumerate() {
                let k = at + (i + 1) * 64;
                let holds = players != 5 || i != 2;
                expected[k + 6] = unit(v);
                expected[k + 7] = if holds { unit(v) } else { 0. };
                if holds {
                    risk += v;
                    peak = peak.max(v);
                    if i == 0 || i == players - 2 {
                        danger = danger.max(v);
                    }
                }
            }
            expected[at + 5] = unit(danger);
            expected[at + 6] = unit(risk / (players - 1) as f32);
            expected[at + 7] = unit(peak);
            clues.reprice(&x, players, spell, &guesses.map(Some), &mut row);
            assert_eq!(row, expected);
        }
    }

    #[test]
    fn projected_clues_match_every_actual_handoff_including_owls() {
        let mut rng = Rng(1617);
        let mut covered = [0; 3];
        let table = super::super::equity_table();
        for seed in 0..40 {
            let n = 2 + (seed % 4) as usize;
            let mut g = Game::new(n, seed, 0).unwrap();
            g.record_events = false;
            let mut history = History::default();
            history.update(&g.observe(None));
            let mut active = None;
            while g.phase != Phase::Finished {
                let seat = g.turn;
                let before = g.observe(Some(seat));
                if active.is_none() && g.phase == Phase::Playing {
                    active = Some(Clues::new(&before, &history));
                }
                let actions = g.legal_actions(seat);
                let a =
                    if g.phase == Phase::Playing && g.minimum <= 4 && g.players[seat].hand[4] > 0 {
                        Action::Cast { spell: 4 }
                    } else {
                        actions[rng.index(actions.len())].clone()
                    };
                g.step(seat, a.clone()).unwrap();
                let o = g.observe(Some(seat));
                history.update(&o);
                if let Some(projected) = &mut active {
                    match a {
                        Action::Cast { spell } => {
                            let success = g.last_transition.as_ref().unwrap().success == Some(true);
                            *projected = projected.cast(spell as usize, success);
                        }
                        Action::TakeSecret { .. } => {
                            projected
                                .reveal(*o.players[seat].secrets.as_ref().unwrap().last().unwrap()
                                    as usize);
                            covered[2] += 1;
                        }
                        _ => {}
                    }
                }
                if g.phase == Phase::Playing
                    && g.turn != seat
                    && let Some(c) = &active
                {
                    let observed = Clues::new(&o, &history);
                    let b = Belief::new(&o).unwrap();
                    let x = Context::new(&o, &history, table).encode(
                        Position::new(&o),
                        b.unseen,
                        Marginals::new(&b),
                        table,
                    );
                    if n == 4 {
                        assert_eq!(c.expand(&x, table), observed.expand(&x, table));
                    }
                    assert_eq!(
                        c.expand_all(&x, n, table),
                        observed.expand_all(&x, n, table)
                    );
                    covered[usize::from(a == Action::Stop)] += 1;
                }
                if g.turn != seat || matches!(g.phase, Phase::Finished | Phase::RoundEnd) {
                    active = None;
                }
            }
        }
        assert!(covered.iter().all(|c| *c > 0));
    }
}

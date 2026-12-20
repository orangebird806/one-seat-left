//! Re-plan on all combinations of three independent information switches.
//! The first operates on the *incoming belief*, upstream of the search.
//! The other two act on the first move's projected history at handoff.
//! They are neither board edits nor three columns of the value network.
use super::{Belief, Book, Memory, Observation, turn};
use crate::insight::physical::EvidenceWeights;
use serde::Serialize;

pub(super) const READ: usize = 1;
pub(super) const SPOKEN: usize = 2;
pub(super) const MISS: usize = 4;
pub(super) const ALL: usize = READ | SPOKEN | MISS;

#[derive(Clone, Copy, Serialize)]
pub struct State {
    pub spell: usize,
    pub values: [Option<f64>; 9],
}

#[derive(Serialize)]
pub struct Signals {
    /// A missing physical baseline is different from a measured zero.
    pub can_read: bool,
    pub states: [State; 8],
    /// The two missing corners of the first vs later calls comparison.
    /// states[5] and states[7] already contain later-only and both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<Calls>,
}

#[derive(Serialize)]
pub struct Calls {
    pub quiet: State,
    pub first: State,
}

pub(crate) fn physical(o: &Observation, b: &Belief, m: &Memory) -> Option<Belief> {
    let mut count = Belief::new(o).ok()?;
    EvidenceWeights::new(&m.history.seats[b.seat])
        .condition(&mut count)
        .ok()?;
    (count.hypotheses.len() == b.hypotheses.len()
        && b.hypotheses
            .iter()
            .zip(&count.hypotheses)
            .all(|(x, y)| x.hand == y.hand))
    .then_some(count)
}

pub(super) fn differs(b: &Belief, count: &Belief) -> bool {
    b.hypotheses
        .iter()
        .zip(&count.hypotheses)
        .any(|(x, y)| (x.weight - y.weight).abs() > 1e-11)
}

/// Removing the first miss flag cannot change a subsequent choice. A
/// surviving first miss has already passed play on. Reprice exactly those
/// leaves instead of doing the same four full continuation searches twice.
fn without_mark(mut state: State, log: &Book, players: usize) -> State {
    let table = log.table.as_ref().expect("recorded table");
    let model: &dyn super::value::Evaluator = if table.field.is_some() {
        super::super::mixed_value()
    } else {
        super::super::value_model(players)
    };
    for leaf in &log.leaves {
        if leaf.play[0].hit != Some(false) {
            continue;
        }
        if let Some(future) = &leaf.future {
            let clues = future.clues.probe(future.clues, false, true);
            let new = model.share(&future.x, players, table, &clues);
            *state.values[leaf.play[0].spell].as_mut().unwrap() += leaf.chance * (new - leaf.value);
        }
    }
    state.spell = (0..9)
        .filter(|&s| state.values[s].is_some())
        .max_by(|&a, &b| {
            state.values[a]
                .unwrap()
                .total_cmp(&state.values[b].unwrap())
        })
        .unwrap();
    state
}

pub(super) fn run(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    depth: u32,
    original: &turn::Result,
    recorded: &Book,
    count: Option<&Belief>,
) -> Option<Signals> {
    if original.values.iter().filter(|v| v.is_finite()).count() < 2 {
        return None;
    }
    let read = count.is_some_and(|k| differs(b, k));
    let n = o.players.len();
    let mut states = [State {
        spell: recorded.initial,
        values: original.values.map(|v| v.is_finite().then_some(v)),
    }; 8];
    // Solve the remaining 2 × 2. Inactive switches are free. Raw scores
    // precede the listener preference, as on the two comparison cards.
    states[ALL ^ MISS] = without_mark(states[ALL], recorded, n);
    for mask in (MISS..ALL).rev() {
        if !read && mask & READ == 0 {
            states[mask] = states[mask | READ];
            states[mask ^ MISS] = states[(mask ^ MISS) | READ];
            continue;
        }
        let dist = if mask & READ == 0 { count? } else { b };
        let mut log = Book {
            probing: true,
            mute: mask & SPOKEN == 0,
            ..Default::default()
        };
        let plan = super::super::evaluate_with::<true>(o, dist, m, depth, &mut log);
        if plan
            .values
            .iter()
            .zip(original.values)
            .any(|(x, y)| x.is_finite() != y.is_finite())
            || !original.values[plan.choice].is_finite()
        {
            return None;
        }
        states[mask] = State {
            spell: plan.choice,
            values: plan.values.map(|v| v.is_finite().then_some(v)),
        };
        states[mask ^ MISS] = without_mark(states[mask], &log, n);
    }
    // Restrict this extra work to a position where the planner actually
    // considers continuing after a hit. Other seats still see the stones,
    // damage and hand sizes. Only their declaration counters and inferred
    // responses change. The caster's own evidence is always retained.
    let sequence = recorded
        .leaves
        .iter()
        .any(|leaf| leaf.play[0].reply.is_some())
        .then(|| {
            let replan = |mute| {
                let mut trial = Book {
                    probing: true,
                    mute,
                    mute_follow: true,
                    ..Default::default()
                };
                let plan = super::super::evaluate_with::<true>(o, b, m, depth, &mut trial);
                State {
                    spell: plan.choice,
                    values: plan.values.map(|v| v.is_finite().then_some(v)),
                }
            };
            Calls {
                quiet: replan(true),
                first: replan(false),
            }
        });
    Some(Signals {
        can_read: count.is_some(),
        states,
        sequence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, insight};
    use magician_engine::{Action, Game};

    // Independently restore the original listener rows at the endpoint of
    // an ordinary search. With minimum 8, a changed unseen count denotes
    // at least one successful potion. The first miss ends the turn.
    #[test]
    fn first_call_and_later_calls_match_an_independent_handoff() {
        use crate::insight::{
            awareness::Clues,
            equity::Table,
            value::{self, Evaluator},
        };
        struct OnlyFirst<'a> {
            base: Clues,
            unseen: u8,
            model: &'a dyn Evaluator,
            first: bool,
        }
        impl Evaluator for OnlyFirst<'_> {
            fn share(
                &self,
                x: &[f32; value::INPUT],
                n: usize,
                table: &Table,
                clues: &Clues,
            ) -> f64 {
                let spent = (x[55] * 6.).round() < f32::from(self.unseen);
                let alternate = if !self.first {
                    clues.probe(self.base, true, false)
                } else if spent {
                    clues.probe(self.base.cast(8, true), true, false)
                } else {
                    // Stopping immediately, or missing on the first cast.
                    *clues
                };
                self.model.share(x, n, table, &alternate)
            }
        }
        for n in 2..=5 {
            let seat = n - 1;
            let mut g = (1..500)
                .map(|seed| Game::new(n, seed, seat).unwrap())
                .find(|g| {
                    let o = g.observe(Some(seat));
                    g.players[seat].hand[8] > 0
                        && (3..=6).contains(&crate::belief::unseen(&o, seat).unwrap()[8])
                })
                .unwrap();
            let mut player = Agent::for_players("expert", n, 0);
            player.observe(&g.observe(Some(seat))).unwrap();
            g.step(seat, Action::Cast { spell: 8 }).unwrap();
            let o = g.observe(Some(seat));
            let lesson = player.lesson(&o).unwrap();
            let seq = lesson.analysis.unwrap().signals.unwrap().sequence.unwrap();
            let m = player.insight.as_deref().unwrap();
            let dist = player.belief.as_ref().unwrap();
            let mut log = Book::default();
            insight::evaluate_with::<true>(&o, dist, m, player.budget, &mut log);
            let table = log.table.as_ref().unwrap();
            let base = Clues::new(&o, &m.history);
            let model: &dyn Evaluator = if table.field.is_some() {
                insight::mixed_value()
            } else {
                insight::value_model(n)
            };
            for (first, actual) in [(true, seq.first), (false, seq.quiet)] {
                let masked = OnlyFirst {
                    base,
                    unseen: dist.unseen[8],
                    model,
                    first,
                };
                let plan = turn::plan(
                    &o,
                    dist,
                    &m.history,
                    table,
                    &masked,
                    insight::policy_limits(player.budget),
                );
                assert_eq!(plan.choice, actual.spell);
                for k in [0, 8] {
                    assert!((actual.values[k].unwrap() - plan.values[k]).abs() < 1e-10);
                }
            }
        }
    }

    #[test]
    fn every_switch_matches_an_independent_search() {
        for n in 2..=5 {
            // A real opening miss gives the next seat incoming information.
            let mut game = (0..100)
                .map(|seed| Game::new(n, seed, 0).unwrap())
                .find(|g| g.players[0].hand[3] == 0)
                .unwrap();
            let mut player = Agent::for_players("expert", n, 0);
            player.observe(&game.observe(Some(1))).unwrap();
            game.step(0, Action::Cast { spell: 3 }).unwrap();
            for hp in [1, 3, 6] {
                let mut seat = player.clone();
                let mut o = game.observe(Some(1));
                o.players[1].hp = hp;
                let log = seat.lesson(&o).unwrap().analysis.unwrap();
                let signals = log.signals.unwrap();
                assert!(signals.can_read);
                let m = seat.insight.as_deref().unwrap();
                let b = seat.belief.as_ref().unwrap();
                let calibrated = insight::adjusted(&o, b, m);
                let b = calibrated.as_ref().unwrap_or(b);
                let plain = physical(&o, b, m).unwrap();
                for (mask, state) in signals.states.iter().enumerate() {
                    let mut trial = Book {
                        probing: true,
                        mute: mask & SPOKEN == 0,
                        unmark: mask & MISS == 0,
                        ..Default::default()
                    };
                    let dist = if mask & READ == 0 { &plain } else { b };
                    let slow = insight::evaluate_with::<true>(&o, dist, m, seat.budget, &mut trial);
                    assert_eq!(state.spell, slow.choice);
                    for (x, y) in state.values.iter().zip(slow.values) {
                        assert_eq!(x.is_some(), y.is_finite());
                        if let Some(x) = x {
                            assert!((x - y).abs() < 1e-12);
                        }
                    }
                }
            }
        }
    }
}

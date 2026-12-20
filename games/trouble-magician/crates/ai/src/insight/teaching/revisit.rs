//! Compare today's recommendation with the continuation actually planned
//! before this successful cast. Recover the old branch from evidence on
//! *that* page even if the student never requested it. Keep just one cast.
use super::{Belief, Book, Follow, Memory, Observation, Step, Table, signals, turn, value};
use crate::insight::{
    adjusted, equity::Position, evaluate_with, mixed_value, policy_limits, value_model,
};
use magician_engine::{Action, Phase};
use serde::Serialize;
use std::sync::Arc;

pub(crate) struct Previous {
    raw: Belief,
    memory: Memory,
    hit: Observation,
}

/// From the previous joint distribution. An actual hit conditions out
/// the zero-copy hands. A subsequent owl face supplies separate evidence.
#[derive(Serialize)]
pub struct Repeat {
    pub number: u64,
    pub spell: usize,
    pub first: f64,
    pub pair: f64,
    pub secret: usize,
    pub conditional: f64,
}

#[derive(Serialize)]
pub struct Revisit {
    pub number: u64,
    pub spell: usize,
    pub advised: usize,
    pub secret: usize,
    /// The old search explicitly considered this particular secret face.
    pub expanded: bool,
    /// Probability of the one branch whose reply we matched.
    pub chance: f64,
    pub expected: Follow,
    /// Old joint belief conditioned on what the *branch* assumed. Never
    /// compare today's marginal to an unconditional, pre-cast marginal.
    pub probabilities: [f64; 9],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tests: Option<Checks>,
    /// Restore the complete conditional belief, then ALSO run the live
    /// choice procedure including any change of table and listener cost.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carried: Option<signals::State>,
}

#[derive(Serialize)]
pub struct Checks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hand: Option<signals::State>,
    pub scope: signals::State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<signals::State>,
    /// Interaction test when no single reversal restores the plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hand_scope: Option<signals::State>,
}

impl Previous {
    pub(crate) fn capture(
        o: &Observation,
        raw: Option<&Belief>,
        memory: Option<&Memory>,
        previous: Option<&Arc<Self>>,
    ) -> Option<Arc<Self>> {
        if !matches!(o.phase, Phase::Playing | Phase::ChooseSecret) || o.viewer != Some(o.turn) {
            return None;
        }
        let t = o.last_transition.as_ref()?;
        if t.player != o.turn || t.sequence != o.sequence {
            return None;
        }
        if let Action::TakeSecret { .. } = t.action {
            let prev = previous?;
            return (prev.hit.phase == Phase::ChooseSecret
                && prev.hit.sequence.checked_add(1) == Some(o.sequence)
                && prev.hit.turn == o.turn
                && o.phase == Phase::Playing)
                .then(|| Arc::clone(prev));
        }
        if !matches!(t.action, Action::Cast { .. }) || t.success != Some(true) {
            return None;
        }
        let memory = memory?;
        let before = memory.last_view()?;
        if before.viewer != o.viewer
            || before.turn != o.turn
            || before.phase != Phase::Playing
            || before.legal_actions.len() <= 1
            || before.sequence.checked_add(1) != Some(o.sequence)
            || before.round != o.round
            || !before.legal_actions.contains(&t.action)
        {
            return None;
        }
        let mut hit = o.clone();
        hit.events = vec![];
        Some(Arc::new(Self {
            raw: raw?.clone(),
            memory: memory.clone(),
            hit,
        }))
    }

    pub(super) fn compare(
        &self,
        o: &Observation,
        b: &Belief,
        m: &Memory,
        depth: u32,
        current: &Book,
        choice: usize,
    ) -> Option<(Repeat, Option<Revisit>)> {
        if current.feint.is_some() || o.turn != self.raw.seat || o.round != self.raw.round {
            return None;
        }
        let old = self.memory.last_view()?;
        let Action::Cast { spell } = self.hit.last_transition.as_ref()?.action else {
            return None;
        };
        let spell = usize::from(spell);
        let secret = if self.hit.phase == Phase::ChooseSecret {
            usize::from(*o.players[o.turn].secrets.as_ref()?.last()?)
        } else {
            0
        };
        let forecast = adjusted(old, &self.raw, &self.memory);
        let prior = forecast.as_ref().unwrap_or(&self.raw);
        let mut log = Book::default();
        let plan = evaluate_with::<true>(old, prior, &self.memory, depth, &mut log);
        if log.feint.is_some() || !plan.values[spell].is_finite() {
            return None;
        }
        let (step, chance) = matched(&log, old, o, spell, secret)?;
        let first = prior.probabilities()[spell];
        let pair: f64 = prior
            .hypotheses
            .iter()
            .filter(|h| h.hand[spell] >= 2)
            .map(|h| h.weight)
            .sum();
        if first <= 0. {
            return None;
        }
        let mut carried = prior.clone();
        carried.update_supported(&self.hit).ok()?;
        debug_assert!((carried.probabilities()[spell] - pair / first).abs() < 1e-8);
        let expanded = step.secret != 0;
        if expanded {
            carried.update_supported(o).ok()?;
        }
        if carried.resets != prior.resets {
            return None;
        }
        let probabilities = carried.probabilities();
        // When the face was not expanded, condition the hand test on
        // that *same observed face* too. Keep the earlier display honest.
        if secret != 0 && !expanded {
            carried.update_supported(o).ok()?;
        }
        if carried.resets != prior.resets
            || carried.unseen != b.unseen
            || carried.hypotheses.len() != b.hypotheses.len()
            || carried
                .hypotheses
                .iter()
                .zip(&b.hypotheses)
                .any(|(a, b)| a.hand != b.hand)
        {
            return None;
        }
        let repeat = Repeat {
            number: self.hit.sequence,
            spell,
            first,
            pair,
            secret,
            conditional: if secret == 0 || expanded {
                probabilities[spell]
            } else {
                carried.probabilities()[spell]
            },
        };
        let Some(expected) = step.reply.filter(|v| v.spell != choice) else {
            return Some((repeat, None));
        };
        let tests = if expected.spell == current.initial {
            // The forecast is still first on raw value. Only the live
            // listener comparison altered the choice.
            None
        } else {
            let table = current.table.as_ref()?;
            let past = log.table.as_ref()?;
            let check = |dist, table, mass| test(o, dist, m, depth, table, mass);
            let hand = signals::differs(&carried, b).then(|| check(&carried, table, None));
            let scope = check(b, table, Some(chance));
            let field =
                (past.field.is_some() || table.field.is_some()).then(|| check(b, past, None));
            let hand_scope = (hand.is_some()
                && [hand, Some(scope), field]
                    .into_iter()
                    .flatten()
                    .all(|s| s.spell != expected.spell))
            .then(|| check(&carried, table, Some(chance)));
            Some(Checks {
                hand,
                scope,
                table: field,
                hand_scope,
            })
        };
        let carried = tests.as_ref().and_then(|t| t.hand).and_then(|before| {
            let plan = crate::insight::evaluate(o, &carried, m, depth);
            let values = plan.values.map(|v| v.is_finite().then_some(v));
            if !values
                .iter()
                .zip(before.values)
                .all(|(x, y)| x.is_some() == y.is_some())
            {
                return None;
            }
            Some(signals::State {
                spell: plan.choice,
                values,
            })
        });
        Some((
            repeat,
            Some(Revisit {
                number: self.hit.sequence,
                spell,
                advised: plan.choice,
                secret,
                expanded,
                expected,
                chance,
                probabilities,
                tests,
                carried,
            }),
        ))
    }
}

// A capped heal may conceal the exact roll in the observation. Only
// attribute a plan if every compatible roll made the same prediction.
fn matched(
    log: &Book,
    old: &Observation,
    o: &Observation,
    spell: usize,
    secret: usize,
) -> Option<(Step, f64)> {
    let before = Position::new(old);
    let after = Position::new(o);
    let mut picked: Option<Step> = None;
    let mut mass = 0.;
    for leaf in &log.leaves {
        let step = leaf.play[0];
        if step.hit != Some(true)
            || step.spell != spell
            || (step.secret != 0 && step.secret != secret)
        {
            continue;
        }
        let p = before.hit(0, spell, step.die.max(1));
        if p.hp != after.hp || p.hand != after.hand || p.secret != after.secret {
            continue;
        }
        if let Some(first) = picked {
            if first.reply != step.reply || first.secret != step.secret {
                return None;
            }
            if first.die != step.die {
                continue;
            }
        }
        picked = Some(step);
        mass += leaf.chance;
    }
    (mass > 0.).then_some((picked?, mass))
}

// Each replay changes one input to the current unmodified planner. Use
// the supplied table, even when testing another hand distribution: a
// change of inferred playing styles would be a second intervention.
fn test(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    depth: u32,
    table: &Table,
    mass: Option<f64>,
) -> signals::State {
    let mut limits = policy_limits(depth);
    if let Some(p) = mass {
        // In the earlier tree, every descendant's probability was also
        // multiplied by the chance of reaching this branch. Restore its
        // remaining search depth and both future probability thresholds.
        limits.depth -= 1;
        limits.threshold /= p;
        limits.reveal /= p;
    }
    let model: &dyn value::Evaluator = if table.field.is_some() {
        mixed_value()
    } else {
        value_model(o.players.len())
    };
    let mut values = turn::plan(o, b, &m.history, table, model, limits).values;
    if mass.is_some() && b.hand_count > 1 {
        // The previous continuation was not a root: very unlikely casts
        // were excluded even from the first decision at this node.
        for (v, prob) in values.iter_mut().zip(value::Marginals::new(b).prob).skip(1) {
            if f64::from(prob) < limits.cutoff {
                *v = f64::NEG_INFINITY;
            }
        }
    }
    let spell = (0..9)
        .max_by(|&i, &j| values[i].total_cmp(&values[j]))
        .unwrap();
    signals::State {
        spell,
        values: values.map(|v| v.is_finite().then_some(v)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, lesson::Notebook};
    use magician_engine::Game;

    #[test]
    fn align_hits_and_owl_draws_without_a_display_log() {
        for n in 2..=5 {
            let seat = n - 1;
            for s in [1, 3, 4, 7] {
                let mut game = (1..10000)
                    .map(|seed| Game::new(n, seed, seat).unwrap())
                    .find(|g| g.players[seat].hand[s] > 0)
                    .unwrap();
                game.record_events = false;
                game.events.clear();
                if s == 3 {
                    game.players[seat].hp = 4;
                }
                let mut model = Agent::for_players("expert", n, 0);
                let mut notes = Notebook::default();
                let old = game.observe(Some(seat));
                model.observe_lesson(&old, &mut notes).unwrap();
                let depth = model.budget;
                let memory = model.insight.as_deref().unwrap();
                let b = model.belief.as_ref().unwrap();
                let mut branch = Book::default();
                evaluate_with::<true>(&old, b, memory, depth, &mut branch);
                assert!(notes.previous.is_none());
                game.step(seat, Action::Cast { spell: s as u8 }).unwrap();
                let hit = game.observe(Some(seat));
                model.observe_lesson(&hit, &mut notes).unwrap();
                let secret = if s == 4 {
                    assert!(notes.previous.is_some());
                    let action = hit.legal_actions[0].clone();
                    game.step(seat, action).unwrap();
                    usize::from(game.players[seat].secrets[0])
                } else {
                    0
                };
                let now = game.observe(Some(seat));
                model.observe_lesson(&now, &mut notes).unwrap();
                model.observe_lesson(&now, &mut notes).unwrap();
                let past = notes.previous.as_deref().unwrap();
                assert_eq!(past.hit.sequence, 1);
                assert_eq!(past.memory.last_view().unwrap().sequence, 0);
                let (step, mass) = matched(&branch, &old, &now, s, secret).unwrap();
                let expected = step.reply.unwrap();
                // No other player has moved. Restoring the old limits
                // must recover the exact continuation, including stop.
                let m = model.insight.as_deref().unwrap();
                let belief = model.belief.as_ref().unwrap();
                let earlier = branch.table.as_ref().unwrap();
                let fixed = test(&now, belief, m, depth, earlier, Some(mass));
                assert_eq!(fixed.spell, expected.spell);
                assert!((fixed.values[fixed.spell].unwrap() - expected.value).abs() < 1e-8);
                assert!((fixed.values[0].unwrap() - expected.stop).abs() < 1e-8);
                if let Some(row) = expected.alternative {
                    assert!((fixed.values[row.spell].unwrap() - row.value).abs() < 1e-8);
                    assert!((belief.probabilities()[row.spell] - row.probability).abs() < 1e-8);
                }
                let mut broken = notes.clone();
                let mut left = now.clone();
                left.sequence += 10;
                model.clone().observe_lesson(&left, &mut broken).unwrap();
                assert!(broken.previous.is_none());
                game.step(seat, Action::Stop).unwrap();
                model
                    .observe_lesson(&game.observe(Some(seat)), &mut notes)
                    .unwrap();
                assert!(notes.previous.is_none());
            }
        }
    }
}

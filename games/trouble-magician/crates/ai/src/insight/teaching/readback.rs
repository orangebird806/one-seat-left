//! How much hinges on ONE belief, e.g. holding a dragon, or a whole hand?
//! This operates on the current distribution of legal hands. The two
//! conditional distributions *within* and *outside* the event stay intact.
//! Correlated marginals can and should move. This is a sensitivity probe,
//! not the effect of ignoring a particular announcement.
use super::{Belief, questions::Question};
use crate::belief::Hand;

#[derive(Clone, Copy)]
pub(super) enum Event {
    Exact(Hand),
    Holds(usize),
}

impl Event {
    fn includes(self, hand: &Hand) -> bool {
        match self {
            Self::Exact(h) => h == *hand,
            Self::Holds(s) => hand[s] != 0,
        }
    }

    pub(super) fn split(self, b: &Belief) -> [f64; 2] {
        // Sum both sides independently: the complement can be tiny.
        let mut mass = [0.; 2];
        for h in &b.hypotheses {
            mass[usize::from(self.includes(&h.hand))] += h.weight;
        }
        mass
    }

    pub(super) fn rescale(self, b: &Belief, from: [f64; 2], to: [f64; 2]) -> Belief {
        let mut tilted = b.clone();
        for h in &mut tilted.hypotheses {
            let side = usize::from(self.includes(&h.hand));
            h.weight = (h.weight / from[side]) * to[side];
        }
        debug_assert!((self.split(&tilted)[1] - to[1]).abs() < 1e-10);
        tilted
    }

    fn tilt(self, b: &Belief, counted: &Belief) -> Option<(Question, Belief)> {
        let from = self.split(b);
        let to = self.split(counted);
        if from.iter().chain(&to).any(|&v| v <= 0.) {
            return None;
        }
        let stone = match self {
            Self::Exact(_) => {
                if from[1] < 0.12 || (from[1] - to[1]).abs() < 0.03 {
                    return None;
                }
                None
            }
            Self::Holds(s) => {
                if (from[1] - to[1]).abs() < 0.06 {
                    return None;
                }
                Some(s)
            }
        };
        let tilted = self.rescale(b, from, to);
        Some((
            Question::Recount {
                stone,
                before: from[1],
                counted: to[1],
            },
            tilted,
        ))
    }
}

/// Freeze the chance of landing the recommended spell. Among the hands
/// where it lands, reset the conditional chance of the leading combination
/// to its physical value. Never touch a single miss hypothesis.
pub(super) fn keeping_hit(b: &Belief, counted: &Belief, spell: usize) -> Option<(f64, Belief)> {
    if spell == 0 || b.hand_count < 2 {
        return None;
    }
    let (i, h) = b
        .hypotheses
        .iter()
        .enumerate()
        .rev()
        .max_by(|(_, a), (_, b)| a.weight.total_cmp(&b.weight))?;
    if h.hand[spell] == 0 || h.weight < 0.12 {
        return None;
    }
    let others = |dist: &Belief| {
        dist.hypotheses
            .iter()
            .filter(|x| x.hand[spell] > 0 && x.hand != h.hand)
            .map(|x| x.weight)
            .sum::<f64>()
    };
    let rest = others(b);
    let base = others(counted);
    let hit = h.weight + rest;
    let modal = counted.hypotheses[i].weight;
    if rest <= 0. || base <= 0. || (1. - hit).abs() < 0.001 {
        return None;
    }
    let changed = hit * modal / (modal + base);
    // At a physically certain hit this repeats an ordinary whole-hand
    // reset. Skip very small changes as well.
    if (changed - h.weight).abs() < 0.03 || (changed - modal).abs() < 0.003 {
        return None;
    }
    let mut dist = b.clone();
    for x in &mut dist.hypotheses {
        if x.hand == h.hand {
            x.weight = changed;
        } else if x.hand[spell] > 0 {
            x.weight = x.weight / rest * (hit * base / (modal + base));
        }
    }
    debug_assert!((dist.probabilities()[spell] - hit).abs() < 1e-10);
    Some((changed, dist))
}

/// Ask about the modal hand, then material presence shifts. Avoid probing
/// both halves of one partition (e.g. either of the last two faces).
pub(super) fn probes(b: &Belief, counted: &Belief) -> Vec<(Question, Belief)> {
    let mut out = vec![];
    if b.hypotheses.len() <= 2 {
        // Restoring one event would just restore the entire baseline.
        return out;
    }
    let mut tested: Vec<Event> = vec![];
    if b.hand_count > 1 {
        // The first maximum, same tie order as Lesson.hands.
        let mut top = &b.hypotheses[0];
        for h in &b.hypotheses[1..] {
            if h.weight > top.weight {
                top = h;
            }
        }
        let event = Event::Exact(top.hand);
        if let Some(probe) = event.tilt(b, counted) {
            tested.push(event);
            out.push(probe);
        }
    }
    for s in 1..=8 {
        let event = Event::Holds(s);
        let Some(probe) = event.tilt(b, counted) else {
            continue;
        };
        let same_test = tested.iter().any(|x| {
            let mut classes = 0_u8;
            for h in &b.hypotheses {
                let bit = x.includes(&h.hand) ^ event.includes(&h.hand);
                classes |= 1 << u8::from(bit);
                if classes == 3 {
                    return false;
                }
            }
            true
        });
        if !same_test {
            tested.push(event);
            out.push(probe);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, insight};
    use magician_engine::{Game, Observation};

    #[test]
    fn one_partition_preserves_support_and_both_conditionals() {
        for n in 2..=5 {
            let o = Game::new(n, 91234, 0).unwrap().observe(Some(0));
            let plain = Belief::new(&o).unwrap();
            let mut b = plain.clone();
            for (i, h) in b.hypotheses.iter_mut().enumerate() {
                h.weight *= if i == 0 { 1e5 } else { 1. + (i % 9) as f64 };
            }
            b.normalize().unwrap();
            let probes = probes(&b, &plain);
            assert!(!probes.is_empty());
            for (q, dist) in probes {
                let Question::Recount {
                    stone,
                    before,
                    counted,
                } = q
                else {
                    panic!()
                };
                let event = stone.map_or(Event::Exact(b.hypotheses[0].hand), Event::Holds);
                assert_eq!(dist.hypotheses.len(), b.hypotheses.len());
                assert_eq!(event.split(&b)[1], before);
                assert_eq!(event.split(&plain)[1], counted);
                let [a, z] = event.split(&dist);
                assert!((z - counted).abs() < 1e-10 && (a + z - 1.).abs() < 1e-10);
                for (x, y) in b.hypotheses.iter().zip(&dist.hypotheses) {
                    assert_eq!(x.hand, y.hand);
                    assert!(y.weight > 0.);
                    let (left, right) = if event.includes(&x.hand) {
                        (before, z)
                    } else {
                        (1. - before, a)
                    };
                    assert!((x.weight / left - y.weight / right).abs() < 1e-8);
                }
            }
        }
    }

    #[test]
    fn recount_goes_back_through_the_playing_policy() {
        let history: Vec<Observation> = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/two-hearts.json"
        ))
        .unwrap();
        let mut player = Agent::for_players("expert", 4, 0);
        for o in &history {
            player.observe(o).unwrap();
        }
        let o = history.last().unwrap();
        let lesson = player.lesson(o).unwrap();
        let analysis = lesson.analysis.unwrap();
        let m = player.insight.as_deref().unwrap();
        let b = insight::adjusted(o, player.belief.as_ref().unwrap(), m).unwrap();
        let counted = super::super::count_only(o, &b, m).unwrap();
        let mut exact = false;
        for (q, dist) in probes(&b, &counted) {
            let Question::Recount { stone, .. } = q else {
                panic!()
            };
            let t = analysis
                .tests
                .iter()
                .find(|t| matches!(t.question,Question::Recount{stone:k,..} if k==stone))
                .unwrap();
            exact |= stone.is_none();
            let play = insight::evaluate(o, &dist, m, player.budget);
            assert_eq!(play.choice, t.spell);
            assert_eq!(play.values.map(|v| v.is_finite().then_some(v)), t.values);
        }
        assert!(exact);
        let (after, tilt) = keeping_hit(&b, &counted, 1).unwrap();
        assert!((b.probabilities()[1] - tilt.probabilities()[1]).abs() < 1e-10);
        assert!(after > 0.034 && after < 0.035);
        for (x, y) in b.hypotheses.iter().zip(&tilt.hypotheses) {
            if x.hand[1] == 0 {
                assert_eq!(x.weight, y.weight);
            }
        }
        let t = analysis
            .tests
            .iter()
            .find(|t| matches!(t.question, Question::KeepHit { .. }))
            .unwrap();
        let plan = insight::evaluate(o, &tilt, m, player.budget);
        assert_eq!(plan.choice, t.spell);
        assert_eq!(plan.values.map(|v| v.is_finite().then_some(v)), t.values);
        assert!(keeping_hit(&b, &counted, 0).is_none());

        // The health rerun must not re-calibrate the tilt or change
        // the chance of the dragon. Compare all four corners directly.
        let Question::KeepHit {
            extra_hp: Some(extra),
            ..
        } = &t.question
        else {
            panic!()
        };
        let mut healthier = o.clone();
        healthier.players[b.seat].hp += 1;
        assert_eq!(extra.hp, healthier.players[b.seat].hp);
        let today = insight::evaluate(o, &b, m, player.budget);
        let just_health = insight::evaluate(&healthier, &b, m, player.budget);
        let both = insight::evaluate(&healthier, &tilt, m, player.budget);
        assert_eq!(extra.spell, both.choice);
        assert_eq!(
            extra.values,
            both.values.map(|v| v.is_finite().then_some(v))
        );
        assert_eq!(
            [today.choice, just_health.choice, plan.choice, both.choice],
            [1, 1, 1, 8]
        );
        assert!(!extra.discretion);
        assert!((both.values[8] - 0.47150032).abs() < 1e-5);
        assert!((both.values[1] - 0.46358525).abs() < 1e-5);
        let issued = analysis
            .tests
            .iter()
            .find(|p| {
                matches!(
                    p.question, Question::Health {seat, hp} if seat == b.seat && hp == extra.hp
                )
            })
            .unwrap();
        assert_eq!(
            issued.values,
            just_health.values.map(|v| v.is_finite().then_some(v))
        );
    }
}

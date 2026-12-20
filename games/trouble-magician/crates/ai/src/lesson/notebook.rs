//! Keep up to three single-clue alternatives. In each, one Bayesian likelihood
//! multiplier is omitted. Subsequent likelihoods, visible removals, misses,
//! plays, and refills are applied as usual. The table history is unaltered.
use super::{Agent, Clue};
use crate::belief::{Belief, Hypothesis};
use crate::insight::teaching::Previous;
use magician_engine::{Action, Observation, Phase};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Omission {
    pub sequence: u64,
    pub belief: Belief,
}

#[derive(Clone, Default)]
pub struct Notebook {
    pub(crate) previous: Option<Arc<Previous>>,
    pub(crate) notes: Vec<Clue>,
    pub(crate) omissions: Vec<Omission>,
    pub(super) history: super::history::History,
    seen: Option<(usize, u32, u64)>,
}

pub(super) fn aligned(lhs: &Belief, rhs: &Belief) -> bool {
    lhs.seat == rhs.seat
        && lhs.sequence == rhs.sequence
        && lhs.round == rhs.round
        && lhs.hypotheses.len() == rhs.hypotheses.len()
        && lhs
            .hypotheses
            .iter()
            .zip(&rhs.hypotheses)
            .all(|(a, b)| a.hand == b.hand)
}

fn distance(a: &Belief, b: &Belief) -> f64 {
    a.hypotheses
        .iter()
        .zip(&b.hypotheses)
        .map(|(x, y)| (x.weight - y.weight).abs())
        .sum::<f64>()
        / 2.
}

impl Notebook {
    fn advance(
        &mut self,
        o: &Observation,
        before: &Belief,
        after: &Belief,
        weighted: &[Hypothesis],
    ) {
        if before.resets != after.resets {
            self.omissions.clear();
            self.history = Default::default();
            return;
        }
        self.history.advance(o, before, after);
        let score = |a: &Hypothesis, b: &Hypothesis| (b.weight / a.weight).clamp(0., 1.);
        self.omissions.retain_mut(|case| {
            let dist = &mut case.belief;
            if !aligned(dist, before) {
                return false;
            }
            if !weighted.is_empty() {
                for ((h, a), b) in dist
                    .hypotheses
                    .iter_mut()
                    .zip(&before.hypotheses)
                    .zip(weighted)
                {
                    h.weight = (h.weight * score(a, b)).max(1e-240);
                }
            }
            dist.update_supported(o).is_ok() && aligned(dist, after)
        });
        // Whenever another seat acts our hand cannot change. New publicly
        // visible draws can nevertheless rule out some of our hypotheses.
        if let Some(t) = &o.last_transition
            && weighted.len() == before.hypotheses.len()
            && !weighted.is_empty()
            && t.player != before.seat
        {
            let mut passive = before.clone();
            if passive.update_supported(o).is_err() || !aligned(&passive, after) {
                return;
            }
            if distance(&passive, after) > 1e-14 {
                self.history.record(t, &passive);
            }
            let without = passive.probabilities();
            let with = after.probabilities();
            if without
                .iter()
                .zip(with)
                .any(|(p, q)| (p - q).abs() >= 0.0005)
            {
                // E[P(choice|hand)] for the two alternatives, conditioning
                // both on exactly the same physical information. Use sums
                // for both partitions rather than subtracting near-one odds.
                let mut masses = [[0.; 2]; 9];
                let mut joint = [[0.; 2]; 9];
                let mut prior = 0;
                for h in &passive.hypotheses {
                    while prior < weighted.len() && weighted[prior].hand != h.hand {
                        prior += 1;
                    }
                    if prior == weighted.len() {
                        return;
                    }
                    let likelihood = score(&before.hypotheses[prior], &weighted[prior]);
                    for k in 1..9 {
                        let side = usize::from(h.hand[k] > 0);
                        masses[k][side] += h.weight;
                        joint[k][side] += h.weight * likelihood;
                    }
                }
                let chances = std::array::from_fn(|k| {
                    if masses[k][0] < 1e-12 || masses[k][1] < 1e-12 {
                        return None;
                    }
                    let rates = std::array::from_fn(|j| joint[k][j] / masses[k][j]);
                    let implied = joint[k][1] / (joint[k][0] + joint[k][1]);
                    debug_assert!((implied - with[k]).abs() < 1e-7);
                    Some(rates)
                });
                self.notes.push(Clue {
                    sequence: t.sequence,
                    player: t.player,
                    action: t.action.clone(),
                    success: t.success,
                    without,
                    with,
                    chances,
                });
                self.omissions.push(Omission {
                    sequence: t.sequence,
                    belief: passive,
                });
            }
        }
        // Use current distance, so a clue that no longer matters after
        // several draws or newly visible stones naturally drops out.
        self.omissions
            .retain(|case| distance(&case.belief, after) > 0.015);
        self.omissions
            .sort_by(|x, y| distance(&y.belief, after).total_cmp(&distance(&x.belief, after)));
        self.omissions.truncate(3);
    }
}

impl Agent {
    pub fn observe_lesson(&mut self, o: &Observation, book: &mut Notebook) -> Result<(), String> {
        let key = (
            o.viewer.ok_or("Participant observation required")?,
            o.round,
            o.sequence,
        );
        if book.seen == Some(key)
            && self
                .belief
                .as_ref()
                .is_some_and(|b| (b.seat, b.round, b.sequence) == key)
        {
            return self.observe(o);
        }
        let old = self.belief.as_ref();
        let reset = old.is_none_or(|b| {
            b.round != o.round
                || b.sequence.checked_add(1) != Some(o.sequence)
                || Some(b.seat) != o.viewer
                || book.seen != Some((b.seat, b.round, b.sequence))
        });
        let capture = o.last_transition.as_ref().is_some_and(|t| {
            t.sequence == o.sequence
                && Some(t.player) != o.viewer
                && matches!(t.action, Action::Stop | Action::Cast { .. })
        });
        let before =
            if !reset && (capture || !book.omissions.is_empty() || !book.history.is_empty()) {
                old.cloned()
            } else {
                None
            };
        let previous = if reset {
            None
        } else {
            Previous::capture(o, old, self.insight.as_deref(), book.previous.as_ref())
        };
        let mut weighted = vec![];
        self.observe_recorded(o, capture.then_some(&mut weighted))?;
        if reset || matches!(o.phase, Phase::Finished | Phase::RoundEnd) {
            *book = Notebook::default();
        } else if let (Some(b), Some(after)) = (before, self.belief.as_ref()) {
            book.advance(o, &b, after, &weighted);
        }
        book.previous = previous;
        book.seen = Some(key);
        Ok(())
    }
}

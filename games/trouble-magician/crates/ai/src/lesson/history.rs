//! Reconstruct today's hand probabilities by adding declaration evidence
//! in order. At each cut, use the ordinary observer up to the cut and
//! physical updates only afterwards. Every row therefore describes the
//! SAME current hand, even if we've cast and refilled since the clue.
//! Unlike Clue::without/with these are not snapshots of what we knew then.
use super::notebook::aligned;
use crate::belief::Belief;
use crate::insight::{calibration, observer::Memory};
use magician_engine::{Action, Observation, Transition};
use serde::Serialize;

// Store a compact vector of weights in the current hypothesis order.
// A busy table must never cause unbounded growth in a cached classroom.
const MAX_WEIGHTS: usize = 8192;
const MAX_STEPS: usize = 32;

#[cfg(test)]
mod checks;

#[derive(Clone)]
struct Cut {
    event: Transition,
    weights: Box<[f64]>,
}

#[derive(Clone, Default)]
pub(super) struct History {
    cuts: Vec<Cut>,
}

#[derive(Serialize)]
pub struct Snapshot {
    /// Same order as Lesson::hands, *not* re-ranked at each cut.
    pub hands: Vec<f64>,
    pub probabilities: [f64; 9],
}

impl Snapshot {
    fn new(b: &Belief, ids: &[usize], weights: Option<&[f64]>) -> Self {
        let weight = |i: usize| weights.map_or(b.hypotheses[i].weight, |w| w[i]);
        let mut probabilities = [0.; 9];
        for (i, h) in b.hypotheses.iter().enumerate() {
            for (s, v) in probabilities.iter_mut().enumerate().skip(1) {
                if h.hand[s] > 0 {
                    *v += weight(i)
                }
            }
        }
        Self {
            hands: ids.iter().map(|&i| weight(i)).collect(),
            probabilities,
        }
    }
}

#[derive(Serialize)]
pub struct Step {
    pub sequence: u64,
    pub player: usize,
    pub action: Action,
    pub success: Option<bool>,
    /// All physical evidence, but only declarations strictly before this one.
    pub before: Snapshot,
}

#[derive(Serialize)]
pub struct Revision {
    pub stone: usize,
    pub without: Snapshot,
}

#[derive(Serialize)]
pub struct Reading {
    /// False means the first row still contains earlier evidence.
    pub from_count: bool,
    pub steps: Vec<Step>,
    /// The final declaration has been applied, before decision-time calibration.
    pub heard: Snapshot,
    /// Leave out the learned correction for a single stone at a time.
    pub revisions: Vec<Revision>,
}

impl History {
    pub(super) fn is_empty(&self) -> bool {
        self.cuts.is_empty()
    }

    fn trim(&mut self, hands: usize) {
        let limit = MAX_STEPS.min(MAX_WEIGHTS / hands.max(1));
        let remove = self.cuts.len().saturating_sub(limit);
        self.cuts.drain(..remove);
    }

    pub(super) fn record(&mut self, t: &Transition, passive: &Belief) {
        self.cuts.push(Cut {
            event: t.clone(),
            weights: passive.hypotheses.iter().map(|h| h.weight).collect(),
        });
        self.trim(passive.hypotheses.len());
    }

    pub(super) fn advance(&mut self, o: &Observation, before: &Belief, after: &Belief) {
        if self.is_empty() {
            return;
        }
        if before.unseen == after.unseen
            && o.last_transition
                .as_ref()
                .is_some_and(|t| t.player != before.seat)
        {
            // No outside faces changed. Ignoring this choice is the identity.
            debug_assert!(
                before
                    .hypotheses
                    .iter()
                    .map(|h| h.hand)
                    .eq(after.hypotheses.iter().map(|h| h.hand))
            );
            return;
        }
        self.trim(after.hypotheses.len());
        for cut in &mut self.cuts {
            if cut.weights.len() != before.hypotheses.len() {
                self.cuts.clear();
                return;
            }
            let mut projected = before.clone();
            for (h, &weight) in projected.hypotheses.iter_mut().zip(&cut.weights) {
                h.weight = weight;
            }
            if projected.update_supported(o).is_err()
                || projected.resets != after.resets
                || !aligned(&projected, after)
            {
                self.cuts.clear();
                return;
            }
            cut.weights = projected.hypotheses.iter().map(|h| h.weight).collect();
        }
    }

    pub(super) fn reading(
        &self,
        o: &Observation,
        raw: &Belief,
        plain: Option<&Belief>,
        m: &Memory,
        ids: &[usize],
        calibrated: bool,
    ) -> Option<Reading> {
        if raw.hypotheses.len() < 2 || self.cuts.is_empty() {
            return None;
        }
        let first = self.cuts.first()?;
        let from_count = plain.is_some_and(|b| {
            b.hypotheses
                .iter()
                .zip(&first.weights)
                .all(|(h, &w)| (h.weight - w).abs() < 1e-9)
        });
        let steps = self
            .cuts
            .iter()
            .map(|cut| {
                let t = &cut.event;
                Step {
                    sequence: t.sequence,
                    player: t.player,
                    action: t.action.clone(),
                    success: t.success,
                    before: Snapshot::new(raw, ids, Some(&cut.weights)),
                }
            })
            .collect();
        let mut revisions = vec![];
        if calibrated {
            calibration::probe(o, raw, m, |stone, b| {
                revisions.push(Revision {
                    stone,
                    without: Snapshot::new(b, ids, None),
                })
            });
        }
        Some(Reading {
            from_count,
            steps,
            heard: Snapshot::new(raw, ids, None),
            revisions,
        })
    }
}

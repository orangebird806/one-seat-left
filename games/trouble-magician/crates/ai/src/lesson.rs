//! Explanations from the same participant observation and policy as real play.
//! The caller supplies one seat's public observations in order. No game, seed,
//! private opponent stones or spectator view crosses this interface.
pub use crate::insight::teaching::Analysis;
use crate::{Agent, Estimate, Version, insight};
use magician_engine::{Action, Observation, Phase};
use serde::Serialize;
#[cfg(test)]
mod calibration_check;
mod history;
mod notebook;
pub use history::Reading;
pub use notebook::Notebook;

#[derive(Serialize)]
pub struct PossibleHand {
    pub stones: Vec<u8>,
    pub probability: f64,
    /// Joint chance of this exact multiset, conditional on physical evidence.
    pub counted: Option<f64>,
}

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Observing,
    Secret,
    OnlyAction,
    Plan,
    Conceal,
    Feint,
}

#[derive(Serialize)]
pub struct Lesson {
    pub version: String,
    pub seat: usize,
    pub sequence: u64,
    pub action: Option<Action>,
    pub reason: Reason,
    pub probabilities: [f64; 9],
    pub physical: [f64; 9],
    pub mean_hand: [f64; 9],
    pub mean_deck: [f64; 9],
    pub hands: Vec<PossibleHand>,
    pub alternatives: usize,
    /// Counts exclude this seat's own attempts. A known absence can
    /// become possible again only after this seat refills.
    pub calls: [u8; 9],
    pub misses: [u8; 9],
    pub draws_after_miss: [Option<u8>; 9],
    pub unseen: [u8; 9],
    pub estimates: Vec<Estimate>,
    pub analysis: Option<Analysis>,
    pub clues: Vec<Clue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<Reading>,
}

/// A local, same-instant comparison. Both sides already saw the public
/// result and any replenishment. Only the right side interpreted the
/// opponent's choice. Neither includes later decision-time calibration.
#[derive(Clone, Serialize)]
pub struct Clue {
    pub sequence: u64,
    pub player: usize,
    pub action: Action,
    pub success: Option<bool>,
    pub without: [f64; 9],
    pub with: [f64; 9],
    /// Choice likelihoods conditional on absence and presence, in that order.
    pub chances: [Option<[f64; 2]>; 9],
}

impl Agent {
    pub fn lesson(&mut self, o: &Observation) -> Result<Lesson, String> {
        self.lesson_with_notes(o, &mut Notebook::default())
    }

    pub fn lesson_with_notes(
        &mut self,
        o: &Observation,
        book: &mut Notebook,
    ) -> Result<Lesson, String> {
        if self.version != Version::Expert4
            || !matches!(o.phase, Phase::Playing | Phase::ChooseSecret)
        {
            return Err("An active game and a supported expert are required".into());
        }
        self.observe_lesson(o, book)?;
        let me = o.viewer.ok_or("No participant")?;
        let mut action = None;
        let mut reason = Reason::Observing;
        let mut estimates = vec![];
        let acting = me == o.turn && o.phase == Phase::Playing;
        let mut analysis = None;
        let memory = self.insight.as_deref().ok_or("Missing observer")?;
        let raw = self.belief.as_ref().ok_or("Missing distribution")?;
        // Calibration is a decision-time operation, never fed back to memory.
        let calibrated = if acting {
            insight::adjusted(o, raw, memory)
        } else {
            None
        };
        let b = calibrated.as_ref().unwrap_or(raw);
        let plain = insight::teaching::count_only(o, b, memory);
        let mut ranked: Vec<_> = b.hypotheses.iter().enumerate().collect();
        ranked.sort_by(|a, b| b.1.weight.total_cmp(&a.1.weight));
        let ids: Vec<_> = ranked.iter().take(3).map(|&(i, _)| i).collect();
        if acting && o.legal_actions.len() == 1 {
            action = Some(o.legal_actions[0].clone());
            reason = Reason::OnlyAction;
        } else if acting {
            let sources = insight::teaching::Readings {
                raw,
                count: plain.as_ref(),
                ids: &ids,
            };
            let (plan, notes) =
                insight::teaching::explain(o, b, sources, memory, self.budget, book);
            let (picked, mut scores) = plan.legal(o)?;
            scores.sort_by(|a, b| {
                b.value.total_cmp(&a.value).then_with(|| {
                    crate::policy::action_id(&b.action).cmp(&crate::policy::action_id(&a.action))
                })
            });
            reason = if notes.misdirection.is_some() {
                Reason::Feint
            } else if notes.discretion.is_some() {
                Reason::Conceal
            } else {
                Reason::Plan
            };
            action = Some(picked);
            estimates = scores;
            analysis = Some(notes);
        } else if me == o.turn && o.phase == Phase::ChooseSecret {
            reason = Reason::Secret;
        }
        let history = &memory.history.seats[me];
        let physical = insight::physical::EvidenceWeights::new(history)
            .at(b.unseen)
            .prob;
        let mut mean_hand = [0.; 9];
        for h in &b.hypotheses {
            for (expected, n) in mean_hand.iter_mut().zip(h.hand) {
                *expected += h.weight * f64::from(n);
            }
        }
        // The remaining unknown faces include other players' secrets and
        // the unrevealed slots. Use exchangeability within this outside pool.
        let outside = usize::from(b.unseen.iter().sum::<u8>() - b.hand_count);
        let mean_deck = std::array::from_fn(|s| {
            if outside == 0 || o.deck_count == 0 {
                0.
            } else {
                (f64::from(b.unseen[s]) - mean_hand[s]).max(0.) * o.deck_count as f64
                    / outside as f64
            }
        });
        let reading =
            book.history
                .reading(o, raw, plain.as_ref(), memory, &ids, calibrated.is_some());
        let hands = ranked
            .into_iter()
            .take(3)
            .map(|(i, h)| PossibleHand {
                probability: h.weight,
                counted: plain.as_ref().map(|dist| dist.hypotheses[i].weight),
                stones: (1..=8)
                    .flat_map(|s| std::iter::repeat_n(s as u8, h.hand[s] as usize))
                    .collect(),
            })
            .collect();
        Ok(Lesson {
            version: self.version.id(),
            seat: me,
            sequence: o.sequence,
            action,
            reason,
            estimates,
            analysis,
            clues: book.notes.clone(),
            reading,
            probabilities: b.probabilities(),
            physical,
            mean_hand,
            mean_deck,
            hands,
            alternatives: b.hypotheses.len(),
            calls: history.signals,
            misses: history.failed,
            draws_after_miss: history.absent.map(|n| (n < u8::MAX).then_some(n)),
            unseen: b.unseen,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::Game;

    #[test]
    fn same_recommendation_and_estimates_as_the_playing_expert() {
        for n in 2..=5 {
            let mut g = Game::new(n, 81312 + n as u64, 0).unwrap();
            let mut adviser = Agent::for_players("expert", n, 127);
            let mut actor = adviser.clone();
            let mut physical = crate::belief::Belief::new(&g.observe(Some(0))).unwrap();
            for step in 0..96 {
                let o = g.observe(Some(0));
                physical.update(&o).unwrap();
                actor.observe(&o).unwrap();
                adviser.observe(&o).unwrap();
                if o.phase == Phase::Finished {
                    break;
                }
                let mut play = None;
                if o.phase != Phase::RoundEnd {
                    let note = adviser.lesson(&o).unwrap();
                    assert!(
                        (note.mean_hand.iter().sum::<f64>() - f64::from(o.players[0].hand_count))
                            .abs()
                            < 1e-8
                    );
                    assert!(
                        (note.mean_deck.iter().sum::<f64>() - o.deck_count as f64).abs() < 1e-8
                    );
                    assert!(note.mean_deck.iter().all(|&x| x >= 0. && x.is_finite()));
                    assert!(
                        note.hands
                            .iter()
                            .all(|h| h.stones.len() == o.players[0].hand_count as usize)
                    );
                    for id in 1..9 {
                        if note.draws_after_miss[id] == Some(0) || note.unseen[id] == 0 {
                            assert_eq!(note.probabilities[id], 0.);
                        }
                        assert!(note.misses[id] <= note.calls[id]);
                        assert!(
                            note.mean_hand[id] + note.mean_deck[id]
                                <= note.unseen[id] as f64 + 1e-8
                        );
                    }
                    for (x, y) in note.physical.into_iter().zip(physical.probabilities()) {
                        assert!((x - y).abs() < 1e-7, "{x} vs {y}");
                    }
                    if g.turn == 0 && g.phase == Phase::Playing {
                        let d = actor.decide(&o).unwrap();
                        assert_eq!(note.action.as_ref(), Some(&d.action));
                        assert_eq!(note.probabilities, d.probabilities);
                        for e in note.estimates {
                            assert_eq!(
                                e.value,
                                d.estimates
                                    .iter()
                                    .find(|x| x.action == e.action)
                                    .unwrap()
                                    .value
                            );
                        }
                        play = Some(d.action);
                    } else {
                        assert!(note.action.is_none() && note.estimates.is_empty());
                    }
                }
                let legal = g.legal_actions(g.turn);
                g.step(
                    g.turn,
                    play.unwrap_or_else(|| legal[step % legal.len()].clone()),
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn rejects_privileged_views_and_has_no_access_to_stock_order() {
        let mut g = Game::new(4, 4342, 2).unwrap();
        let mut guide = Agent::for_players("expert", 4, 1);
        assert!(guide.lesson(&g.observe_all_hands()).is_err());
        assert!(guide.lesson(&g.observe_with_own_hand(2)).is_err());
        let a = guide.clone().lesson(&g.observe(Some(2))).unwrap();
        g.deck.reverse();
        g.secret_pool.reverse();
        let b = guide.lesson(&g.observe(Some(2))).unwrap();
        assert_eq!(
            serde_json::to_value(a).unwrap(),
            serde_json::to_value(b).unwrap()
        );
    }
}

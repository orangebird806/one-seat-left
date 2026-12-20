//! Soft evidence from an opponent's action, never from their true private observation.
//! The physical posterior is exact; this additional opponent model is deliberately approximate.
use crate::{
    belief::Belief,
    policy::{prior, tactical_values},
};
use magician_engine::{Action, Observation, Phase};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Tracker {
    pub previous: Option<Observation>,
    pub updates: u64,
    pub styles: [[f64; 3]; 5],
}
fn softmax(scores: &[f64], index: usize, temperature: f64) -> f64 {
    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let denom: f64 = scores
        .iter()
        .map(|&v| ((v - max) * temperature).exp())
        .sum();
    ((scores[index] - max) * temperature).exp() / denom
}
fn perspective(o: &Observation, actor: usize, hand: &[u8; 9]) -> Observation {
    let me = o.viewer.unwrap();
    let mut v = o.clone();
    v.events.clear();
    v.viewer = Some(actor);
    v.players[me].hand = Some(
        (1..=8)
            .flat_map(|s| std::iter::repeat_n(s as u8, hand[s] as usize))
            .collect(),
    );
    v.players[actor].hand = None;
    for (i, p) in v.players.iter_mut().enumerate() {
        p.secrets = if i == actor { Some(vec![]) } else { None };
    }
    v.legal_actions = (v.minimum..=8)
        .map(|spell| Action::Cast { spell })
        .collect();
    let can_stop = o.last_transition.as_ref().is_some_and(|t| {
        t.player == actor
            && (t.success == Some(true) || matches!(t.action, Action::TakeSecret { .. }))
    });
    if can_stop {
        v.legal_actions.push(Action::Stop);
    }
    v
}
impl Tracker {
    pub fn observe(&mut self, b: &mut Belief, o: &Observation, strength: f64) {
        let Some(before) = self.previous.as_ref() else {
            self.previous = Some(o.clone());
            return;
        };
        if o.sequence <= before.sequence {
            return;
        }
        let transition = o.last_transition.as_ref();
        if let Some(t) = transition.filter(|t| {
            o.sequence == before.sequence + 1
                && b.sequence == before.sequence
                && o.round == before.round
                && t.sequence == o.sequence
                && t.player != b.seat
                && t.player == before.turn
                && before.phase == Phase::Playing
                && matches!(t.action, Action::Cast { .. } | Action::Stop)
        }) {
            let actor = t.player;
            // Their collected secrets are private. Avoid inventing their exact card knowledge.
            if actor < o.players.len() && before.players[actor].secret_count == 0 {
                let mut models = self.styles[actor];
                if models.iter().sum::<f64>() == 0.0 {
                    models = [0.2, 0.65, 0.15];
                }
                let mut likelihoods = Vec::with_capacity(b.hypotheses.len());
                let mut evidence = [0.0; 3];
                for h in &b.hypotheses {
                    let view = perspective(before, actor, &h.hand);
                    let probs = prior(&view);
                    let values = tactical_values(&view, &probs);
                    let Some(index) = values.iter().position(|x| x.0 == t.action) else {
                        likelihoods.push(1.0);
                        continue;
                    };
                    let tactical: Vec<_> = values.iter().map(|x| x.1).collect();
                    let conservative: Vec<_> = values
                        .iter()
                        .map(|x| match x.0 {
                            Action::Cast { spell } => probs[spell as usize],
                            _ => 0.8,
                        })
                        .collect();
                    let p = [
                        1.0 / values.len() as f64,
                        softmax(&tactical, index, 3.5),
                        softmax(&conservative, index, 6.0),
                    ];
                    for i in 0..3 {
                        evidence[i] += h.weight * p[i];
                    }
                    let model: f64 = (0..3).map(|i| models[i] * p[i]).sum();
                    let amount = strength.clamp(0.0, 0.85);
                    likelihoods.push((1.0 - amount) / values.len() as f64 + amount * model);
                }
                for (h, p) in b.hypotheses.iter_mut().zip(likelihoods) {
                    h.weight *= p;
                }
                let _ = b.normalize();
                // Infer a coarse style for each opponent, with floors to keep unusual play possible.
                let sum: f64 = (0..3).map(|i| models[i] * evidence[i]).sum();
                if sum > 0.0 {
                    for i in 0..3 {
                        self.styles[actor][i] = 0.1 / 3.0 + 0.9 * models[i] * evidence[i] / sum;
                    }
                }
                self.updates += 1;
            }
        }
        self.previous = Some(o.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::Game;
    #[test]
    fn evidence_never_deletes_physically_possible_hands_and_repeated_frames_are_idempotent() {
        let mut g = Game::new(2, 19, 1).unwrap();
        let mut b = Belief::new(&g.observe(Some(0))).unwrap();
        let mut model = Tracker::default();
        model.observe(&mut b, &g.observe(Some(0)), 0.4);
        let before = b.hypotheses.len();
        g.step(1, Action::Cast { spell: 8 }).unwrap();
        let o = g.observe(Some(0));
        model.observe(&mut b, &o, 0.4);
        assert_eq!(b.hypotheses.len(), before);
        assert_eq!(model.updates, 1);
        assert!(b.hypotheses.iter().all(|h| h.weight > 0.0));
        let stored = serde_json::to_string(&b).unwrap();
        model.observe(&mut b, &o, 0.4);
        assert_eq!(stored, serde_json::to_string(&b).unwrap());
    }
    #[test]
    fn skips_private_secret_knowledge_and_gaps() {
        let mut g = Game::new(2, 19, 1).unwrap();
        g.players[1].secrets.push(g.secret_pool[0].take().unwrap());
        let mut b = Belief::new(&g.observe(Some(0))).unwrap();
        let mut t = Tracker::default();
        t.observe(&mut b, &g.observe(Some(0)), 0.4);
        g.step(1, Action::Cast { spell: 8 }).unwrap();
        t.observe(&mut b, &g.observe(Some(0)), 0.4);
        assert_eq!(t.updates, 0);
    }
}

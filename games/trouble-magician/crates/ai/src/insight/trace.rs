//! Reconstruct a possible listener's observations from a participant's record.
//! A sampled current hand is insufficient. Other players saw our *old* hand
//! before refills. Sample that history backwards, conditioning on each draw.
use super::observer::{Memory, Observer, Options};
use crate::{
    belief::{Belief, Hand, choose},
    rng::Rng,
};
use magician_engine::{Action, Game, Observation, Phase};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Trace {
    frames: Vec<Frame>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Frame {
    before: Observation,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    refill: Option<Belief>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Scenario {
    hands: Vec<Hand>,
    secrets: Vec<u8>,
}

impl Trace {
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
    pub fn clear(&mut self) {
        self.frames.clear();
    }
    pub fn push(&mut self, before: &Observation, old: &Belief, new: &Belief) {
        if self.frames.len() >= 128 || old.resets != new.resets {
            self.clear();
            return;
        }
        if self.frames.is_empty()
            && before.sequence != 0
            && !before
                .last_transition
                .as_ref()
                .is_some_and(|t| t.action == Action::NextRound)
        {
            return;
        }
        self.frames.push(Frame {
            before: before.clone(),
            refill: (new.hand_count > old.hand_count).then(|| old.clone()),
        });
    }

    /// All hands here belong to the sampled world. No engine state of the
    /// running game is passed in. Secrets are kept in order of acquisition.
    pub fn sample(&self, simulated: &Game, rng: &mut Rng) -> Option<Scenario> {
        let me = simulated.turn;
        let next = (me + 1) % 4;
        let mut hand = simulated.players[me].hand;
        let mut hands = Vec::with_capacity(self.frames.len());
        let mut transition = simulated.last_transition.as_ref();
        for f in self.frames.iter().rev() {
            let t = transition?;
            if t.sequence != f.before.sequence + 1 || f.before.viewer != Some(me) {
                return None;
            }
            if t.player == me {
                if let Some(b) = &f.refill {
                    let absent = match t.action {
                        Action::Cast { spell } if t.success == Some(false) => Some(spell as usize),
                        _ => None,
                    };
                    hand = predecessor(b, hand, absent, rng)?;
                } else if let Action::Cast { spell } = t.action
                    && t.success == Some(true)
                {
                    hand[spell as usize] += 1;
                }
            }
            if hand.iter().sum::<u8>() != f.before.players[me].hand_count {
                return None;
            }
            hands.push(hand);
            transition = f.before.last_transition.as_ref();
        }
        hands.reverse();
        Some(Scenario {
            hands,
            secrets: simulated.players[next].secrets.clone(),
        })
    }

    pub fn replay(
        &self,
        scenario: &Scenario,
        now: &Observation,
        model: &Observer,
    ) -> Option<(Belief, Memory)> {
        let seat = now.viewer?;
        let mut snapshots = self
            .frames
            .iter()
            .zip(&scenario.hands)
            .map(|(frame, hand)| project(&frame.before, seat, *hand, &scenario.secrets))
            .chain(std::iter::once(Some(now.clone())));
        let opening = snapshots.next()??;
        let mut b = Belief::new(&opening).ok()?;
        let mut m = Memory::default();
        m.init(&opening);
        for snapshot in snapshots {
            m.observe(&mut b, &snapshot?, model, Options::default())
                .ok()?;
        }
        Some((b, m))
    }
}

fn predecessor(
    prior: &Belief,
    current: Hand,
    absent: Option<usize>,
    rng: &mut Rng,
) -> Option<Hand> {
    // The denominator C(outside,draws) is common to every compatible parent.
    let mut total = 0.;
    let mut pick = None;
    'parent: for h in &prior.hypotheses {
        if absent.is_some_and(|s| h.hand[s] > 0) {
            continue;
        }
        let mut p = h.weight;
        for s in 1..=8 {
            if h.hand[s] > current[s] {
                continue 'parent;
            }
            if h.hand[s] < current[s] {
                p *= choose(prior.unseen[s] - h.hand[s], current[s] - h.hand[s]);
            }
        }
        if p > 0. {
            total += p;
            if rng.unit() * total < p {
                pick = Some(h.hand);
            }
        }
    }
    pick
}

fn project(old: &Observation, listener: usize, hand: Hand, secrets: &[u8]) -> Option<Observation> {
    let me = old.viewer?;
    let mut o = old.clone();
    o.viewer = Some(listener);
    o.players[me].secrets = None;
    o.players[me].hand = Some(
        (1..=8)
            .flat_map(|s| std::iter::repeat_n(s as u8, hand[s] as usize))
            .collect(),
    );
    o.players[listener].hand = None;
    o.players[listener].secrets = Some(secrets.get(..o.players[listener].secret_count)?.to_vec());
    o.legal_actions.clear();
    if o.turn == listener {
        match o.phase {
            Phase::Playing => {
                o.legal_actions
                    .extend((o.minimum..=8).map(|spell| Action::Cast { spell }));
                if o.last_transition.as_ref().is_some_and(|t| {
                    t.player == listener
                        && (t.success == Some(true)
                            || matches!(t.action, Action::TakeSecret { .. }))
                }) {
                    o.legal_actions.push(Action::Stop);
                }
            }
            Phase::ChooseSecret => o.legal_actions.extend(
                o.secret_slots
                    .iter()
                    .map(|&index| Action::TakeSecret { index }),
            ),
            _ => return None,
        }
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{belief::Hypothesis, insight::opponent_model};

    #[test]
    fn backwards_draw_accounts_for_how_many_copies_remained() {
        let mut b = Belief::new(&Game::new(4, 80, 0).unwrap().observe(Some(0))).unwrap();
        let mut a = [0; 9];
        let mut z = a;
        a[5] = 1;
        z[7] = 1;
        b.unseen = [0; 9];
        b.unseen[5] = 4;
        b.unseen[7] = 1;
        b.hand_count = 1;
        b.hypotheses = vec![
            Hypothesis {
                hand: a,
                weight: 0.8,
            },
            Hypothesis {
                hand: z,
                weight: 0.2,
            },
        ];
        let mut h = a;
        h[7] = 1;
        let mut rng = Rng(322029);
        let hits = (0..10000)
            .filter(|_| predecessor(&b, h, None, &mut rng) == Some(a))
            .count();
        // Four ways to draw a 5 offset the 4:1 prior in favor of holding it.
        assert!((4800..5200).contains(&hits));
        assert_eq!(predecessor(&b, h, Some(5), &mut rng), Some(z));
        assert_eq!(predecessor(&b, h, Some(7), &mut rng), Some(a));
    }

    #[test]
    fn projected_observations_and_replayed_beliefs_match_the_listener() {
        let mut rng = Rng(88991);
        let mut checked = 0;
        let mut refills = 0;
        for seed in 0..8 {
            let model = opponent_model(4);
            let mut g = Game::new(4, 153 + seed, 0).unwrap();
            g.events.clear();
            g.record_events = false;
            let mut me = Belief::new(&g.observe(Some(0))).unwrap();
            let mut them = Belief::new(&g.observe(Some(1))).unwrap();
            let mut a = Memory::default();
            let mut b = Memory::default();
            a.init(&g.observe(Some(0)));
            b.init(&g.observe(Some(1)));
            let mut history = vec![];
            while g.result.is_none() && g.sequence < 16 {
                let mine = g.observe(Some(0));
                let listener = g.observe(Some(1));
                let view = project(&mine, 1, g.players[0].hand, &g.players[1].secrets).unwrap();
                assert_eq!(
                    serde_json::to_value(view).unwrap(),
                    serde_json::to_value(&listener).unwrap()
                );
                if g.turn == 0 && g.cast_count == 0 && g.sequence != 0 {
                    let actual = Scenario {
                        hands: history.clone(),
                        secrets: g.players[1].secrets.clone(),
                    };
                    let archived: Trace =
                        serde_json::from_slice(&serde_json::to_vec(&a.trace).unwrap()).unwrap();
                    let (again, m) = archived.replay(&actual, &listener, model).unwrap();
                    assert_eq!(again.probabilities(), them.probabilities());
                    assert_eq!(m.updates, b.updates);
                    for i in 0..4 {
                        assert_eq!(
                            m.style_probabilities(&again, i),
                            b.style_probabilities(&them, i)
                        );
                    }
                    // A different compatible trajectory always leaves the
                    // speaker's sampled hand physically possible throughout.
                    let sample = archived.sample(&g, &mut rng).unwrap();
                    let (other, _) = archived.replay(&sample, &listener, model).unwrap();
                    assert_eq!(other.resets, 0);
                    assert!(other.hypotheses.iter().any(|h| h.hand == g.players[1].hand));
                    checked += 1;
                    refills += archived
                        .frames
                        .iter()
                        .filter(|f| f.refill.is_some())
                        .count();
                }
                history.push(g.players[0].hand);
                let t = g.turn;
                let action = if g.phase == Phase::ChooseSecret {
                    g.legal_actions(t)[0].clone()
                } else if g.cast_count > 0 {
                    Action::Stop
                } else {
                    let hand = g.players[t].hand;
                    let spell = [4, 3, 8, 6, 7, 5, 2, 1]
                        .into_iter()
                        .find(|&s| hand[s] > 0)
                        .unwrap();
                    Action::Cast { spell: spell as u8 }
                };
                g.step(t, action).unwrap();
                a.observe(
                    &mut me,
                    &g.observe(Some(0)),
                    model,
                    Options {
                        recall: true,
                        ..Default::default()
                    },
                )
                .unwrap();
                b.observe(&mut them, &g.observe(Some(1)), model, Options::default())
                    .unwrap();
            }
        }
        assert!(checked >= 8 && refills >= 8);
    }
}

//! Versioned, reproducible policies. Public entry points accept ONLY sanitized Observation values.
mod behavior;
pub mod belief;
pub mod features;
pub mod insight;
pub mod learning_env;
pub mod lesson;
pub mod neural;
mod neural_search;
mod planner;
pub mod policy;
mod rng;
mod search;
mod terminal_guard;
use magician_engine::{Action, Observation};
use rng::Rng;
pub use search::Estimate;
use serde::{Deserialize, Serialize};
mod versions;
pub use versions::Version;
#[derive(Clone, Serialize, Deserialize)]
pub struct Agent {
    pub version: Version,
    pub budget: u32,
    pub belief: Option<belief::Belief>,
    rng: Rng,
    #[serde(default)]
    pub weights: policy::Weights,
    #[serde(default)]
    pub opponent_model: behavior::Tracker,
    /// Easy remembers only its most recent attempt, across other players' turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_miss: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    insight: Option<Box<insight::observer::Memory>>,
}
#[derive(Serialize)]
pub struct Decision {
    pub action: Action,
    pub version: String,
    pub samples: u32,
    pub belief_states: usize,
    pub probabilities: [f64; 9],
    pub estimates: Vec<Estimate>,
    pub elapsed_ms: f64,
}
impl Agent {
    pub fn new(version: Version, seed: u64, budget: u32) -> Self {
        Self {
            version,
            budget: if version == Version::PreviousExpert {
                version.default_budget()
            } else if budget == 0 && version == Version::Normal {
                0
            } else {
                budget.clamp(1, 100000)
            },
            belief: None,
            rng: Rng(seed),
            last_miss: None,
            insight: None,
            opponent_model: Default::default(),
            weights: if let Version::Planning(amount) = version {
                // First improve continuation estimates, then gradually shift
                // to the historical long-horizon planner's risk preferences.
                let t = f64::from(amount.saturating_sub(50)) / 50.;
                policy::Weights {
                    continuation: 0.8 * f64::from(amount.min(50)) / 50.,
                    damage: 1. - 0.30 * t,
                    risk: 1. - 0.35 * t,
                    ..Default::default()
                }
            } else if matches!(
                version,
                Version::Champion
                    | Version::Behavior
                    | Version::Strategist
                    | Version::Champion3
                    | Version::PreviousExpert
            ) {
                policy::Weights {
                    damage: 0.7,
                    risk: 0.65,
                    behavior: if matches!(version, Version::Champion3 | Version::PreviousExpert) {
                        0.8
                    } else if matches!(version, Version::Behavior | Version::Strategist) {
                        0.4
                    } else {
                        0.0
                    },
                    foresight: if version == Version::Strategist {
                        0.5
                    } else {
                        0.0
                    },
                    ..Default::default()
                }
            } else {
                policy::Weights::default()
            },
        }
    }
    pub fn difficulty(d: &str, seed: u64) -> Self {
        let version = Version::difficulty(d);
        Self::new(version, seed, version.default_budget())
    }
    pub fn for_players(d: &str, n: usize, seed: u64) -> Self {
        let version = Version::difficulty(d).for_players(n);
        Self::new(version, seed, version.default_budget())
    }
    pub fn observe(&mut self, o: &Observation) -> Result<(), String> {
        self.observe_recorded(o, None)
    }

    fn observe_recorded(
        &mut self,
        o: &Observation,
        record: Option<&mut Vec<belief::Hypothesis>>,
    ) -> Result<(), String> {
        if o.ruleset != magician_engine::RULESET {
            return Err("Unsupported ruleset".into());
        }
        let me = o.viewer.ok_or("Participant observation required")?;
        let inventory = belief::unseen(o, me)?;
        if o.secret_slots
            .iter()
            .enumerate()
            .any(|(i, s)| o.secret_slots[..i].contains(s))
            || o.legal_actions.iter().any(|a| match a {
                Action::Cast { spell } => {
                    o.phase != magician_engine::Phase::Playing
                        || me != o.turn
                        || !(o.minimum..=8).contains(spell)
                }
                Action::Stop => o.phase != magician_engine::Phase::Playing || me != o.turn,
                Action::TakeSecret { index } => {
                    o.phase != magician_engine::Phase::ChooseSecret
                        || me != o.turn
                        || !o.secret_slots.contains(index)
                }
                Action::NextRound => o.phase != magician_engine::Phase::RoundEnd,
            })
        {
            return Err("Invalid legal-action metadata".into());
        }
        if o.turn >= o.players.len()
            || o.board[0] != 0
            || o.deck_count > 36
            || o.players.iter().any(|p| p.secret_count > 4 || p.score > 14)
            || o.secret_slots.len() + o.players.iter().map(|p| p.secret_count).sum::<usize>() > 4
            || (o.phase == magician_engine::Phase::Playing
                && o.players.iter().any(|p| p.hand_count == 0 || p.hp == 0))
            || !(1..=8).contains(&o.minimum)
            || o.secret_slots.iter().any(|&s| s >= 4)
            || o.players[me].hand.is_some()
            || o.players
                .iter()
                .enumerate()
                .any(|(s, p)| s != me && p.secrets.is_some())
            || o.players[me]
                .secrets
                .as_ref()
                .is_none_or(|s| s.len() != o.players[me].secret_count)
            || inventory.iter().map(|&x| x as usize).sum::<usize>()
                != o.players[me].hand_count as usize
                    + o.deck_count
                    + o.secret_slots.len()
                    + o.players
                        .iter()
                        .enumerate()
                        .filter(|(s, _)| *s != me)
                        .map(|(_, p)| p.secret_count)
                        .sum::<usize>()
        {
            return Err("Invalid or privileged observation".into());
        }
        if o.last_transition.as_ref().is_some_and(|t| {
            t.player >= o.players.len()
                || matches!(t.action,Action::Cast{spell}if !(1..=8).contains(&spell))
        }) {
            return Err("Invalid transition".into());
        }
        if self.version == Version::Normal {
            let resolved = self.version.for_players(o.players.len());
            let budget = if self.budget == 0 {
                resolved.default_budget()
            } else {
                self.budget
            };
            *self = Self::new(resolved, self.rng.0, budget);
        }
        if self.version == Version::Expert4 {
            let memory = self.insight.get_or_insert_with(Default::default);
            if let Some(b) = &mut self.belief {
                return insight::observe(b, memory, o, record);
            }
            self.belief = Some(belief::Belief::new(o)?);
            memory.init(o);
            return Ok(());
        }
        if self.version == Version::Apprentice2 {
            let previous = self.belief.as_ref();
            if previous.is_none_or(|b| {
                b.round != o.round || b.seat != me || o.sequence > b.sequence.saturating_add(1)
            }) {
                self.last_miss = None;
            }
            if let Some(t) = o.last_transition.as_ref().filter(|t| {
                t.sequence == o.sequence
                    && t.player == me
                    && previous.is_none_or(|b| b.round != o.round || b.sequence < o.sequence)
            }) && let Action::Cast { spell } = t.action
            {
                self.last_miss = (t.success == Some(false)).then_some(spell);
            }
        }
        if let Some(b) = &mut self.belief {
            if self.weights.behavior > 0.0 {
                self.opponent_model.observe(b, o, self.weights.behavior);
            }
            b.update(o)
        } else {
            self.belief = Some(belief::Belief::new(o)?);
            if self.weights.behavior > 0.0 {
                self.opponent_model.previous = Some(o.clone());
            }
            Ok(())
        }
    }
    pub fn decide(&mut self, o: &Observation) -> Result<Decision, String> {
        if self.version == Version::PreviousExpert {
            let network =
                neural::frozen_network(o.players.len()).ok_or("Unsupported player count")?;
            let mut result = neural::decide(self, network, o)?;
            result.version = self.version.id();
            return Ok(result);
        }
        self.base_decision(o)
    }

    // Round-three networks use the planner's decision as an input. The
    // teacher and the lookahead leaves must never apply the network twice.
    fn base_decision(&mut self, o: &Observation) -> Result<Decision, String> {
        let start = std::time::Instant::now();
        if o.legal_actions.is_empty() {
            return Err("No legal action for this viewer".into());
        }
        self.observe(o)?;
        if matches!(
            o.phase,
            magician_engine::Phase::Playing | magician_engine::Phase::ChooseSecret
        ) && o.viewer != Some(o.turn)
        {
            return Err("Not this participant's turn".into());
        }
        let b = self.belief.as_ref().unwrap();
        let adjusted = self
            .insight
            .as_deref()
            .filter(|_| self.version == Version::Expert4)
            .and_then(|m| insight::adjusted(o, b, m));
        let b = adjusted.as_ref().unwrap_or(b);
        let probabilities = if matches!(self.version, Version::Apprentice | Version::Apprentice2) {
            policy::prior(o)
        } else {
            b.probabilities()
        };
        let mut estimates = vec![];
        let mut samples = 0;
        let action = if o.legal_actions.len() == 1 {
            o.legal_actions[0].clone()
        } else if o.phase == magician_engine::Phase::ChooseSecret {
            o.legal_actions[self.rng.index(o.legal_actions.len())].clone()
        } else {
            match self.version {
                Version::Apprentice | Version::Apprentice2 => {
                    if o.legal_actions.contains(&Action::Stop) {
                        Action::Stop
                    } else {
                        o.legal_actions
                            .iter()
                            .filter_map(|a| {
                                if let Action::Cast { spell } = a {
                                    let avoid = self.version == Version::Apprentice2
                                        && o.players[o.turn].hp == 1
                                        && self.last_miss == Some(*spell);
                                    Some((
                                        a,
                                        if avoid {
                                            -1.0
                                        } else {
                                            probabilities[*spell as usize]
                                        },
                                    ))
                                } else {
                                    None
                                }
                            })
                            .max_by(|a, b| a.1.total_cmp(&b.1))
                            .unwrap()
                            .0
                            .clone()
                    }
                }
                Version::Normal => unreachable!("resolved on observation"),
                Version::Memory(amount) => policy::memory(o, &probabilities, amount),
                Version::Blend(amount) => policy::blend(o, &probabilities, amount),
                Version::BlendTenths(amount) => policy::blend_tenths(o, &probabilities, amount),
                Version::Careful(amount) => policy::careful(o, &probabilities, amount),
                Version::Expert4 => {
                    let result =
                        insight::evaluate(o, b, self.insight.as_deref().unwrap(), self.budget);
                    let (choice, scores) = result.legal(o)?;
                    estimates = scores;
                    choice
                }
                Version::Tactician => policy::greedy(o, &probabilities),
                Version::Rollout => {
                    estimates = search::flat(o, b, &mut self.rng, self.budget);
                    samples = self.budget * o.legal_actions.len() as u32;
                    estimates
                        .iter()
                        .max_by(|a, b| a.value.total_cmp(&b.value))
                        .unwrap()
                        .action
                        .clone()
                }
                Version::Ismcts => {
                    estimates = search::tree(o, b, &mut self.rng, self.budget);
                    samples = self.budget.max(16);
                    estimates
                        .iter()
                        .max_by(|a, b| {
                            a.visits
                                .cmp(&b.visits)
                                .then_with(|| a.value.total_cmp(&b.value))
                        })
                        .unwrap()
                        .action
                        .clone()
                }
                Version::BeliefSearch => {
                    estimates = search::belief_tree(o, b, &mut self.rng, self.budget);
                    samples = self.budget.max(16);
                    estimates
                        .iter()
                        .max_by(|a, b| {
                            a.visits
                                .cmp(&b.visits)
                                .then_with(|| a.value.total_cmp(&b.value))
                        })
                        .unwrap()
                        .action
                        .clone()
                }
                Version::Planner
                | Version::Planning(_)
                | Version::Champion
                | Version::Behavior
                | Version::Strategist
                | Version::Champion3
                | Version::PreviousExpert => {
                    estimates = planner::plan(o, b, self.budget.clamp(1, 5), &self.weights);
                    estimates
                        .iter()
                        .max_by(|a, b| a.value.total_cmp(&b.value))
                        .unwrap()
                        .action
                        .clone()
                }
            }
        };
        Ok(Decision {
            action,
            version: self.version.id(),
            samples,
            belief_states: b.hypotheses.len(),
            probabilities,
            estimates,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::{Game, Phase};
    #[test]
    fn no_hidden_state_influence_and_reproducible_snapshots() {
        let g = Game::new(3, 123, 0).unwrap();
        let mut changed = g.clone();
        changed.rng = 999;
        changed.deck.reverse();
        let a = changed.players[0].hand.iter().position(|&n| n > 0).unwrap();
        let b = changed.deck[0] as usize;
        changed.players[0].hand[a] -= 1;
        changed.players[0].hand[b] += 1;
        changed.deck[0] = a as u8;
        let observation = g.observe(Some(0));
        assert_eq!(
            serde_json::to_value(&observation).unwrap(),
            serde_json::to_value(changed.observe(Some(0))).unwrap()
        );
        for version in [
            Version::Apprentice,
            Version::Apprentice2,
            Version::Tactician,
            Version::Rollout,
            Version::Ismcts,
            Version::BeliefSearch,
            Version::Planner,
            Version::Champion,
            Version::Behavior,
            Version::Strategist,
            Version::Champion3,
            Version::PreviousExpert,
            Version::Memory(25),
            Version::Blend(50),
            Version::Expert4,
        ] {
            let mut agent = Agent::new(version, 44, 2);
            agent.observe(&observation).unwrap();
            let mut copy: Agent =
                serde_json::from_str(&serde_json::to_string(&agent).unwrap()).unwrap();
            let x = agent.decide(&observation).unwrap();
            let y = copy.decide(&changed.observe(Some(0))).unwrap();
            assert_eq!(x.action, y.action);
            assert_eq!(x.probabilities, y.probabilities);
            assert_eq!(
                serde_json::to_value(x.estimates).unwrap(),
                serde_json::to_value(y.estimates).unwrap()
            );
            assert!(observation.legal_actions.contains(&x.action));
        }
    }
    #[test]
    fn fractional_blend_ids_preserve_the_integer_grid() {
        for percent in 0..=100 {
            let v = Version::Blend(percent);
            assert_eq!(Version::try_from(v.id()).unwrap(), v);
            assert_eq!(f64::from(percent) / 100., f64::from(percent) * 10. / 1000.);
        }
        for amount in [1, 39, 51, 53, 139, 999] {
            let v = Version::BlendTenths(amount);
            assert_eq!(Version::try_from(v.id()).unwrap(), v);
        }
        for bad in [
            "blend-1.",
            "blend-1.23",
            "blend-1.0",
            "blend-100.1",
            "blend-1.a",
        ] {
            assert!(Version::try_from(bad.to_owned()).is_err());
        }
    }

    #[test]
    fn hard_matches_the_original_network_and_teacher_for_every_seat() {
        for n in 2..=5 {
            let network = neural::promoted_network(n).unwrap();
            let mut g = Game::new(n, 45373 + n as u64, 0).unwrap();
            let mut hard = vec![Agent::difficulty("hard", 71); n];
            let mut old = vec![neural::base_agent(71); n];
            while g.phase != Phase::Finished {
                for i in 0..n {
                    let view = g.observe(Some(i));
                    hard[i].observe(&view).unwrap();
                    old[i].observe(&view).unwrap();
                }
                let i = g.turn;
                let o = g.observe(Some(i));
                if g.sequence.is_multiple_of(7) {
                    let snapshot = serde_json::to_vec(&hard[i]).unwrap();
                    hard[i] = serde_json::from_slice(&snapshot).unwrap();
                }
                let d = hard[i].decide(&o).unwrap();
                let reference = neural::decide(&mut old[i], &network, &o).unwrap();
                assert_eq!(d.version, "r3");
                assert_eq!(d.action, reference.action);
                assert_eq!(d.probabilities, reference.probabilities);
                assert_eq!(d.samples, reference.samples);
                assert_eq!(hard[i].rng.0, old[i].rng.0);
                g.step(i, d.action).unwrap();
            }
        }
    }

    #[test]
    fn easy_changes_only_a_repeated_miss_at_one_hp_and_stops_after_success() {
        let mut changed = 0;
        let mut repeated = 0;
        for n in 2..=5 {
            let mut g = Game::new(n, 813 + n as u64, 0).unwrap();
            let mut bots = vec![Agent::difficulty("easy", 17); n];
            let mut old = vec![Agent::new(Version::Apprentice, 17, 1); n];
            let mut last = vec![None; n];
            while g.phase != Phase::Finished {
                for i in 0..n {
                    let o = g.observe(Some(i));
                    bots[i].observe(&o).unwrap();
                    old[i].observe(&o).unwrap();
                    assert_eq!(bots[i].last_miss, last[i]);
                }
                let i = g.turn;
                let o = g.observe(Some(i));
                let prior = old[i].decide(&o).unwrap().action;
                let a = bots[i].decide(&o).unwrap().action;
                if o.legal_actions.contains(&Action::Stop) {
                    assert_eq!(a, Action::Stop);
                }
                if matches!(prior, Action::Cast{spell} if Some(spell) == last[i])
                    && g.players[i].hp == 1
                {
                    assert_ne!(a, prior);
                    changed += 1;
                    let mut copy: Agent =
                        serde_json::from_slice(&serde_json::to_vec(&bots[i]).unwrap()).unwrap();
                    assert_eq!(copy.decide(&o).unwrap().action, a);
                } else {
                    assert_eq!(a, prior);
                    repeated +=
                        usize::from(matches!(a, Action::Cast{spell} if Some(spell) == last[i]));
                }
                g.step(i, a.clone()).unwrap();
                match a {
                    Action::Cast { spell } => {
                        last[i] = (g.last_transition.as_ref().unwrap().success == Some(false))
                            .then_some(spell)
                    }
                    Action::NextRound => last.fill(None),
                    _ => {}
                }
            }
        }
        assert!(changed > 0 && repeated > 0);
    }
    #[test]
    fn failure_memory_and_idempotent_observations() {
        let mut g = (0..100)
            .map(|s| Game::new(2, s, 0).unwrap())
            .find(|g| g.players[0].hand[1] == 0)
            .unwrap();
        let mut a = Agent::difficulty("normal", 1);
        a.observe(&g.observe(Some(0))).unwrap();
        g.step(0, Action::Cast { spell: 1 }).unwrap();
        a.observe(&g.observe(Some(0))).unwrap();
        assert_eq!(a.belief.as_ref().unwrap().probabilities()[1], 0.0);
        let saved = serde_json::to_string(&a).unwrap();
        a.observe(&g.observe(Some(0))).unwrap();
        assert_eq!(saved, serde_json::to_string(&a).unwrap());
    }
    #[test]
    fn reject_privileged_or_malformed_inputs() {
        let g = Game::new(2, 1, 0).unwrap();
        let mut o = g.observe(Some(0));
        let mut a = Agent::difficulty("expert", 1);
        o.players[0].hand = Some(vec![8; 5]);
        assert!(a.decide(&o).is_err());
        o = g.observe(Some(0));
        o.legal_actions.push(Action::Cast { spell: 99 });
        assert!(a.decide(&o).is_err());
    }
    #[test]
    fn behavioral_memory_resumes_and_cannot_access_a_different_hidden_world() {
        let mut g = (0..100)
            .map(|seed| Game::new(2, seed, 1).unwrap())
            .find(|g| g.players[1].hand[8] == 0)
            .unwrap();
        let mut a = Agent::new(Version::Champion3, 77, 5);
        a.observe(&g.observe(Some(0))).unwrap();
        g.step(1, Action::Cast { spell: 8 }).unwrap();
        a.observe(&g.observe(Some(0))).unwrap();
        assert_eq!(a.opponent_model.updates, 1);
        let mut copy: Agent = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        let mut hidden = g.clone();
        let old = hidden.players[0].hand.iter().position(|&n| n > 0).unwrap();
        let new = hidden.deck[0] as usize;
        hidden.players[0].hand[old] -= 1;
        hidden.players[0].hand[new] += 1;
        hidden.deck[0] = old as u8;
        hidden.rng = 123456;
        let x = a.decide(&g.observe(Some(0))).unwrap();
        let y = copy.decide(&hidden.observe(Some(0))).unwrap();
        assert_eq!(x.action, y.action);
        assert_eq!(x.probabilities, y.probabilities);
        assert_eq!(
            serde_json::to_value(&a).unwrap(),
            serde_json::to_value(&copy).unwrap()
        );
    }
    #[test]
    fn all_preserved_versions_can_finish_a_match() {
        for version in [
            Version::Apprentice,
            Version::Apprentice2,
            Version::Tactician,
            Version::Rollout,
            Version::Ismcts,
            Version::BeliefSearch,
            Version::Planner,
            Version::Champion,
            Version::Behavior,
            Version::Strategist,
            Version::Champion3,
            Version::PreviousExpert,
            Version::Memory(25),
            Version::Blend(50),
            Version::Expert4,
        ] {
            let mut g = Game::new(2, 81, 0).unwrap();
            let mut agents = [
                Agent::new(version, 51, 2),
                Agent::new(Version::Tactician, 52, 1),
            ];
            for _ in 0..1000 {
                if g.phase == Phase::Finished {
                    break;
                }
                for (s, a) in agents.iter_mut().enumerate() {
                    a.observe(&g.observe(Some(s))).unwrap();
                }
                let actor = g.turn;
                let d = agents[actor].decide(&g.observe(Some(actor))).unwrap();
                g.step(actor, d.action).unwrap();
            }
            assert_eq!(g.phase, Phase::Finished);
        }
    }
}

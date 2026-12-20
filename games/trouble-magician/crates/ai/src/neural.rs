//! Small portable residual actor/critic, trained offline. No ML runtime needed for inference.
use crate::features::{ACTIONS, Features, INPUT, SCHEMA};
use crate::{Agent, Decision, Version};
use magician_engine::Observation;
use serde::{Deserialize, Serialize};
pub fn base_agent(seed: u64) -> Agent {
    Agent::new(Version::Champion3, seed, 5)
}
pub fn decide(agent: &mut Agent, network: &Network, o: &Observation) -> Result<Decision, String> {
    let started = std::time::Instant::now();
    let mut d = agent.base_decision(o)?;
    let f = crate::features::encode(o, agent, &d);
    let (choice, search_active) = select_action(agent, network, o, &f);
    d.action = crate::features::action(choice).unwrap();
    d.samples = if search_active {
        network.lookahead_samples
    } else {
        0
    };
    d.version = format!("residual-nn-v1/{}", network.id);
    d.elapsed_ms = started.elapsed().as_secs_f64() * 1000.;
    Ok(d)
}
/// Shared deployed/training-opponent routing; simulated search continuations use the raw actor.
pub(crate) fn select_action(
    agent: &mut Agent,
    network: &Network,
    o: &Observation,
    f: &Features,
) -> (usize, bool) {
    let search_active = network.lookahead_samples > 0
        && o.phase == magician_engine::Phase::Playing
        && f.mask.iter().filter(|&&m| m > 0).count() > 1
        && o.players.iter().map(|p| p.score).max().unwrap_or(0) >= network.lookahead_min_score;
    let choice = if search_active {
        crate::neural_search::choose(o, agent, network, f)
    } else {
        network.best(f)
    };
    let choice = if network.terminal_guard {
        crate::terminal_guard::choose(o, agent, network, f, choice)
    } else {
        choice
    };
    (choice, search_active)
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Layer {
    pub weight: Vec<Vec<f32>>,
    pub bias: Vec<f32>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Network {
    #[serde(default)]
    pub terminal_guard: bool,
    #[serde(default)]
    pub gate: Option<Layer>,
    #[serde(default)]
    pub lookahead_terminal: bool,
    #[serde(default)]
    pub lookahead_min_score: u32,
    #[serde(default)]
    pub lookahead_prior: f32,
    #[serde(default)]
    pub critic_hidden: Vec<Layer>,
    #[serde(default)]
    pub lookahead_samples: u32,
    #[serde(default)]
    pub lookahead_confidence: f32,
    #[serde(default = "one")]
    pub prior_scale: f32,
    pub schema: String,
    pub id: String,
    pub hidden: Vec<Layer>,
    pub actor: Layer,
    pub critic: Layer,
}
fn one() -> f32 {
    1.
}
/// Frozen round 3 expert. Kept for older rooms, training and baseline comparisons.
/// Referenced checkpoint files are immutable. New promotions require new IDs and holdouts.
pub fn promoted_network(players: usize) -> Option<Network> {
    frozen_network(players).cloned()
}

/// One immutable copy per model. The room snapshot only needs the policy
/// ID and each seat's own memory, even if every seat uses the old expert.
pub(crate) fn frozen_network(players: usize) -> Option<&'static Network> {
    use std::sync::OnceLock;
    static DUEL: OnceLock<Network> = OnceLock::new();
    static THREE_FIVE: OnceLock<Network> = OnceLock::new();
    static FOUR: OnceLock<Network> = OnceLock::new();
    let (slot, source) = match players {
        2 => (
            &DUEL,
            include_str!("../../../models/nn-round3/nn-r3-mixwide-160.json"),
        ),
        3 | 5 => (
            &THREE_FIVE,
            include_str!("../../../models/nn-round2/nn-ppo-v6-128.json"),
        ),
        4 => (
            &FOUR,
            include_str!("../../../models/nn-round2/nn-ppo-v8-144.json"),
        ),
        _ => return None,
    };
    Some(slot.get_or_init(|| {
        let model: Network = serde_json::from_str(source).expect("embedded promoted network");
        model.validate().expect("valid promoted network");
        model
    }))
}
fn layer(l: &Layer, x: &[f32]) -> Vec<f32> {
    l.weight
        .iter()
        .zip(&l.bias)
        .map(|(w, b)| w.iter().zip(x).fold(*b, |sum, (a, x)| sum + a * x))
        .collect()
}
impl Network {
    pub fn load(path: &str) -> Result<Self, String> {
        let n: Self = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        n.validate()?;
        Ok(n)
    }
    pub fn validate(&self) -> Result<(), String> {
        let format_ok =
            (self.schema == SCHEMA && self.critic_hidden.is_empty() && self.gate.is_none())
                || (self.schema == "public-belief-256-v2"
                    && self.critic_hidden.len() == 2
                    && self.gate.is_none())
                || (self.schema == "public-belief-256-v3"
                    && self.gate.is_some()
                    && matches!(self.critic_hidden.len(), 0 | 2))
                || (self.schema == "public-belief-256-v4"
                    && self.terminal_guard
                    && matches!(self.critic_hidden.len(), 0 | 2));
        if !format_ok
            || (self.terminal_guard && self.schema != "public-belief-256-v4")
            || !self.lookahead_prior.is_finite()
            || !(0.0..=1.0).contains(&self.lookahead_prior)
            || self.lookahead_min_score > 20
            || self.lookahead_samples > 256
            || !self.lookahead_confidence.is_finite()
            || !(0.0..=4.0).contains(&self.lookahead_confidence)
            || self.hidden.len() != 2
            || self.id.is_empty()
            || !self.prior_scale.is_finite()
            || !(0.0..=1.0).contains(&self.prior_scale)
        {
            return Err("Unsupported network schema".into());
        }
        fn check(l: &Layer, input: usize, output: usize) -> bool {
            output > 0
                && output <= 512
                && l.bias.len() == output
                && l.weight.len() == output
                && l.weight
                    .iter()
                    .all(|w| w.len() == input && w.iter().all(|x| x.is_finite() && x.abs() <= 100.))
                && l.bias.iter().all(|x| x.is_finite() && x.abs() <= 100.)
        }
        let a = self.hidden[0].bias.len();
        let b = self.hidden[1].bias.len();
        if self.gate.as_ref().is_some_and(|g| !check(g, b, 1)) {
            return Err("Invalid prior gate".into());
        }
        let critic_input = if self.critic_hidden.is_empty() {
            b
        } else {
            let c = self.critic_hidden[0].bias.len();
            let d = self.critic_hidden[1].bias.len();
            if !check(&self.critic_hidden[0], INPUT, c) || !check(&self.critic_hidden[1], c, d) {
                return Err("Invalid independent critic".into());
            }
            d
        };
        if !check(&self.hidden[0], INPUT, a)
            || !check(&self.hidden[1], a, b)
            || !check(&self.actor, b, ACTIONS)
            || !check(&self.critic, critic_input, 1)
        {
            return Err("Invalid network dimensions/weights".into());
        }
        Ok(())
    }
    pub(crate) fn actor_forward(&self, f: &Features) -> ([f32; ACTIONS], Vec<f32>) {
        let mut h = f.x.clone();
        for l in &self.hidden {
            h = layer(l, &h).into_iter().map(f32::tanh).collect();
        }
        let residual = layer(&self.actor, &h);
        let scale = self.prior_scale
            * self
                .gate
                .as_ref()
                .map(|g| 1. + layer(g, &h)[0].tanh())
                .unwrap_or(1.);
        let mut logits = f.base;
        for i in 0..ACTIONS {
            if f.mask[i] > 0 {
                logits[i] = logits[i] * scale + residual[i];
            } else {
                logits[i] = -1e9;
            }
        }
        (logits, h)
    }
    pub fn forward(&self, f: &Features) -> ([f32; ACTIONS], f32) {
        let (logits, mut h) = self.actor_forward(f);
        if !self.critic_hidden.is_empty() {
            h = f.x.clone();
            for l in &self.critic_hidden {
                h = layer(l, &h).into_iter().map(f32::tanh).collect();
            }
        }
        (logits, layer(&self.critic, &h)[0])
    }
    pub fn best(&self, f: &Features) -> usize {
        let (p, _) = self.actor_forward(f);
        (0..ACTIONS)
            .filter(|&i| f.mask[i] > 0)
            .max_by(|&a, &b| p[a].total_cmp(&p[b]))
            .unwrap()
    }
}

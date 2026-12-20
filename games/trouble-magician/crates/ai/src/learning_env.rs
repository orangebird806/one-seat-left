//! Batched local research environment. The only policy inputs returned are sanitized Features.
use crate::{
    Agent, Decision,
    features::{self, Features},
    neural::Network,
    rng::Rng,
};
use magician_engine::{Action, Game, Phase};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
#[derive(Clone, Serialize, Deserialize)]
struct Env {
    game: Game,
    agents: Vec<Agent>,
    learner: usize,
    nn: Vec<bool>,
    opponent_id: Option<String>,
    episode: u64,
    cached: Features,
    potential: f32,
}
#[derive(Serialize, Deserialize)]
struct Batch {
    #[serde(default)]
    league: Vec<String>,
    #[serde(default)]
    expert_only: bool,
    envs: Vec<Env>,
    rng: Rng,
    next_episode: u64,
    counts: Vec<usize>,
    models: BTreeMap<String, Network>,
    current_opponent: Option<String>,
    fraction: f64,
}
fn observe_all(env: &mut Env) {
    for (s, a) in env.agents.iter_mut().enumerate() {
        a.observe(&env.game.observe(Some(s))).unwrap();
    }
}
fn teacher(env: &mut Env, seat: usize) -> Decision {
    env.agents[seat]
        .decide(&env.game.observe(Some(seat)))
        .unwrap()
}
fn refresh(env: &mut Env) {
    let seat = env.learner;
    let d = teacher(env, seat);
    env.cached = features::encode(&env.game.observe(Some(seat)), &env.agents[seat], &d);
    env.potential = potential(&env.game, seat);
}
fn potential(g: &Game, seat: usize) -> f32 {
    if g.phase == Phase::Finished {
        return 0.;
    }
    let own = &g.players[seat];
    let other: f32 = g
        .players
        .iter()
        .enumerate()
        .filter(|(s, _)| *s != seat)
        .map(|(_, p)| p.score as f32)
        .sum::<f32>()
        / (g.players.len() - 1) as f32;
    0.12 * (own.score as f32 - other)
        + 0.02 * (own.hp as f32 - 3.)
        + 0.04 * own.secrets.len() as f32
}
fn seek(env: &mut Env, net: Option<&Network>) {
    for _ in 0..2000 {
        if env.game.phase == Phase::Finished {
            return;
        }
        if env.game.phase != Phase::RoundEnd && env.game.turn == env.learner {
            refresh(env);
            return;
        }
        let actor = env.game.turn;
        let action = if env.game.phase == Phase::RoundEnd {
            Action::NextRound
        } else {
            let d = teacher(env, actor);
            if env.nn[actor] {
                if let Some(net) = net {
                    let f =
                        features::encode(&env.game.observe(Some(actor)), &env.agents[actor], &d);
                    let choice = crate::neural::select_action(
                        &mut env.agents[actor],
                        net,
                        &env.game.observe(Some(actor)),
                        &f,
                    )
                    .0;
                    features::action(choice).unwrap()
                } else {
                    d.action
                }
            } else {
                d.action
            }
        };
        env.game.step(actor, action).unwrap();
        observe_all(env);
    }
    panic!("Training environment stalled");
}
impl Batch {
    fn new(
        count: usize,
        seed: u64,
        counts: Vec<usize>,
        fraction: f64,
        expert_only: bool,
    ) -> Result<Self, String> {
        if count == 0
            || count > 128
            || counts.is_empty()
            || counts.iter().any(|n| !(2..=5).contains(n))
        {
            return Err("Invalid batch dimensions".into());
        }
        let mut b = Self {
            league: vec![],
            expert_only,
            envs: vec![],
            rng: Rng(seed),
            next_episode: 0,
            counts,
            models: BTreeMap::new(),
            current_opponent: None,
            fraction: fraction.clamp(0., 1.),
        };
        for _ in 0..count {
            let env = b.reset();
            b.envs.push(env);
        }
        Ok(b)
    }
    fn reset(&mut self) -> Env {
        loop {
            let id = self.next_episode;
            self.next_episode += 1;
            let n = self.counts[id as usize % self.counts.len()];
            let opponent_id = if self.league.is_empty() {
                self.current_opponent.clone()
            } else {
                Some(self.league[self.rng.next() as usize % self.league.len()].clone())
            };
            let learner = (id as usize / self.counts.len()) % n;
            let mut game = Game::new(n, self.rng.next(), 0).unwrap();
            game.record_events = false;
            game.events.clear();
            let mut agents = vec![];
            let mut nn = vec![];
            for s in 0..n {
                let use_nn =
                    s != learner && opponent_id.is_some() && self.rng.unit() < self.fraction;
                nn.push(use_nn);
                let difficulty = if s == learner || use_nn || self.expert_only {
                    "expert"
                } else {
                    // Draw independently: (episode + seat) % 6 excludes normal
                    // opponents entirely in two-player games as learner seats alternate.
                    match self.rng.next() % 6 {
                        0 => "normal",
                        1 => "hard",
                        _ => "expert",
                    }
                };
                let seed = self.rng.next();
                agents.push(if difficulty == "expert" {
                    crate::neural::base_agent(seed)
                } else if difficulty == "hard" {
                    // Freeze historical training-mixture semantics despite UI difficulty remapping.
                    Agent::new(crate::Version::Planner, seed, 2)
                } else {
                    Agent::new(crate::Version::Tactician, seed, 1)
                });
            }
            let empty = Features {
                x: vec![],
                base: [0.; 14],
                mask: [0; 14],
                teacher: 0,
            };
            let mut env = Env {
                game,
                agents,
                learner,
                nn,
                opponent_id,
                episode: id,
                cached: empty,
                potential: 0.,
            };
            observe_all(&mut env);
            let opponent = env.opponent_id.clone();
            seek(
                &mut env,
                opponent.as_deref().and_then(|id| self.models.get(id)),
            );
            if env.game.phase != Phase::Finished {
                return env;
            }
        }
    }
    fn frames(&self) -> Value {
        json!(self.envs.iter().map(|e|json!({"features":e.cached,"episode":e.episode,"seat":e.learner,"players":e.game.players.len(),"potential":e.potential})).collect::<Vec<_>>())
    }
    fn step(&mut self, actions: Vec<usize>) -> Result<Value, String> {
        if actions.len() != self.envs.len()
            || actions
                .iter()
                .zip(&self.envs)
                .any(|(&a, e)| a >= 14 || e.cached.mask[a] == 0)
        {
            return Err("Invalid batched action; no environments were advanced".into());
        }
        let mut reward = vec![];
        let mut done = vec![];
        let mut completed = vec![];
        for (i, id) in actions.into_iter().enumerate() {
            let e = &mut self.envs[i];
            let before = e.potential;
            let actor = e.learner;
            e.game
                .step(actor, features::action(id).unwrap())
                .map_err(|e| e.to_string())?;
            observe_all(e);
            seek(
                e,
                e.opponent_id.as_deref().and_then(|id| self.models.get(id)),
            );
            let terminal = e.game.phase == Phase::Finished;
            let win = if terminal && e.game.winners.contains(&actor) {
                1.0 / e.game.winners.len() as f32
            } else {
                0.
            };
            let r = if terminal {
                win - 1. / e.game.players.len() as f32 - before
            } else {
                e.potential - before
            };
            reward.push(r);
            done.push(terminal);
            if terminal {
                completed.push(json!({"episode":e.episode,"players":e.game.players.len(),"win":win,"seat":actor,"neural_opponents":e.nn.iter().filter(|&&v|v).count(),"opponent_id":e.opponent_id}));
                self.envs[i] = self.reset();
            }
        }
        Ok(json!({"frames":self.frames(),"reward":reward,"done":done,"completed":completed}))
    }
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Info,
    League {
        paths: Vec<String>,
    },
    Targets,
    Init {
        #[serde(default)]
        expert_only: bool,
        envs: usize,
        seed: u64,
        players: Vec<usize>,
        #[serde(default)]
        opponent_fraction: f64,
    },
    Step {
        actions: Vec<usize>,
    },
    Frames,
    Opponent {
        path: String,
    },
    Save {
        path: String,
    },
    Load {
        path: String,
    },
    Infer {
        path: String,
        features: Vec<Features>,
    },
}
pub fn serve() {
    let mut batch: Option<Batch> = None;
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let result: Result<Value, String> = (|| {
            let c: Command = serde_json::from_str(&line.map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            match c {
                Command::Info => Ok(
                    json!({"environment":"magician-learning-r3","opponent_mix":"independent-draw-v2","network_schemas":["public-belief-256-v1","public-belief-256-v2","public-belief-256-v3","public-belief-256-v4"]}),
                ),
                Command::Init {
                    expert_only,
                    envs,
                    seed,
                    players,
                    opponent_fraction,
                } => {
                    batch = Some(Batch::new(
                        envs,
                        seed,
                        players,
                        opponent_fraction,
                        expert_only,
                    )?);
                    Ok(json!({"frames":batch.as_ref().unwrap().frames()}))
                }
                Command::Infer { path, features } => {
                    let n = Network::load(&path)?;
                    for f in &features {
                        f.validate()?;
                    }
                    Ok(json!(
                        features
                            .iter()
                            .map(|f| {
                                let (p, v) = n.forward(f);
                                json!({"logits":p,"value":v,"action":n.best(f)})
                            })
                            .collect::<Vec<_>>()
                    ))
                }
                Command::Load { path } => {
                    batch = Some(
                        serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                            .map_err(|e| e.to_string())?,
                    );
                    Ok(json!({"frames":batch.as_ref().unwrap().frames()}))
                }
                other => {
                    let b = batch.as_mut().ok_or("Initialize batch first")?;
                    match other {
                        Command::Step { actions } => b.step(actions),
                        Command::Frames => Ok(json!({"frames":b.frames()})),
                        Command::League { paths } => {
                            if paths.is_empty() {
                                return Err("League must contain at least one model".into());
                            }
                            let mut pending = BTreeMap::new();
                            for path in paths {
                                let model = Network::load(&path)?;
                                for existing in [b.models.get(&model.id), pending.get(&model.id)]
                                    .into_iter()
                                    .flatten()
                                {
                                    if serde_json::to_value(existing).unwrap()
                                        != serde_json::to_value(&model).unwrap()
                                    {
                                        return Err("League model ID has different weights".into());
                                    }
                                }
                                pending.insert(model.id.clone(), model);
                            }
                            b.league = pending.keys().cloned().collect();
                            b.models.extend(pending);
                            Ok(json!({"ok":true,"models":b.league}))
                        }
                        Command::Targets => {
                            let mut rows = vec![];
                            for env in &b.envs {
                                let mut values = vec![None; 14];
                                if env.cached.mask.iter().filter(|&&m| m > 0).count() > 1 {
                                    for id in 0..14 {
                                        if env.cached.mask[id] == 0 {
                                            continue;
                                        }
                                        // Simulator-only counterfactual rewards. Hidden state is never a feature.
                                        let mut branch = env.clone();
                                        branch
                                            .game
                                            .step(branch.learner, features::action(id).unwrap())
                                            .unwrap();
                                        observe_all(&mut branch);
                                        for _ in 0..20000 {
                                            if branch.game.phase == Phase::Finished {
                                                break;
                                            }
                                            let actor = branch.game.turn;
                                            let action = if branch.game.phase == Phase::RoundEnd {
                                                Action::NextRound
                                            } else {
                                                let d = teacher(&mut branch, actor);
                                                if branch.nn[actor] {
                                                    if let Some(net) = branch
                                                        .opponent_id
                                                        .as_ref()
                                                        .and_then(|id| b.models.get(id))
                                                    {
                                                        let f = features::encode(
                                                            &branch.game.observe(Some(actor)),
                                                            &branch.agents[actor],
                                                            &d,
                                                        );
                                                        let choice = crate::neural::select_action(
                                                            &mut branch.agents[actor],
                                                            net,
                                                            &branch.game.observe(Some(actor)),
                                                            &f,
                                                        )
                                                        .0;
                                                        features::action(choice).unwrap()
                                                    } else {
                                                        d.action
                                                    }
                                                } else {
                                                    d.action
                                                }
                                            };
                                            branch.game.step(actor, action).unwrap();
                                            observe_all(&mut branch);
                                        }
                                        assert_eq!(branch.game.phase, Phase::Finished);
                                        values[id] = Some(
                                            if branch.game.winners.contains(&branch.learner) {
                                                1. / branch.game.winners.len() as f32
                                            } else {
                                                0.
                                            },
                                        );
                                    }
                                }
                                rows.push(values);
                            }
                            Ok(json!({"targets":rows}))
                        }
                        Command::Opponent { path } => {
                            let net = Network::load(&path)?;
                            let id = net.id.clone();
                            if let Some(existing) = b.models.get(&id)
                                && serde_json::to_value(existing).unwrap()
                                    != serde_json::to_value(&net).unwrap()
                            {
                                return Err(
                                    "Opponent ID already has different immutable weights".into()
                                );
                            }
                            b.models.insert(id.clone(), net);
                            b.current_opponent = Some(id);
                            Ok(json!({"ok":true}))
                        }
                        Command::Save { path } => {
                            std::fs::write(path, serde_json::to_vec(b).map_err(|e| e.to_string())?)
                                .map_err(|e| e.to_string())?;
                            Ok(json!({"ok":true}))
                        }
                        _ => unreachable!(),
                    }
                }
            }
        })();
        let value = match result {
            Ok(v) => v,
            Err(e) => json!({"error":e}),
        };
        if writeln!(out, "{value}").and_then(|_| out.flush()).is_err() {
            break;
        }
    }
}
#[cfg(test)]
mod mixture_tests {
    use super::*;
    #[test]
    fn two_player_opponent_mix_covers_every_frozen_style() {
        let batch = Batch::new(128, 531902, vec![2], 0., false).unwrap();
        let mut counts = [0usize; 3];
        for e in &batch.envs {
            let version = e.agents[1 - e.learner].version;
            match version {
                crate::Version::Tactician => counts[0] += 1,
                crate::Version::Planner => counts[1] += 1,
                crate::Version::Champion3 => counts[2] += 1,
                _ => panic!("unexpected mixture policy"),
            }
        }
        assert!(counts.iter().all(|&n| n > 0), "missing a style: {counts:?}");
    }
}

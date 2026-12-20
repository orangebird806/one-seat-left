use crate::{
    belief::Belief,
    policy::{determinize, outcome, prior, rollout, tactical_values},
    rng::Rng,
};
use magician_engine::{Action, Observation, Phase};
use serde::Serialize;
use std::collections::HashMap;
#[derive(Clone, Serialize)]
pub struct Estimate {
    pub action: Action,
    pub visits: u32,
    pub value: f64,
}
pub fn flat(o: &Observation, b: &Belief, rng: &mut Rng, samples: u32) -> Vec<Estimate> {
    let n = o.legal_actions.len();
    let mut result: Vec<_> = o
        .legal_actions
        .iter()
        .map(|a| Estimate {
            action: a.clone(),
            visits: 0,
            value: 0.0,
        })
        .collect();
    for _ in 0..samples.max(1) {
        let world = determinize(o, b, rng).unwrap();
        for arm in &mut result {
            let mut g = world.clone();
            g.step(o.turn, arm.action.clone()).unwrap();
            let v = rollout(g)[o.turn];
            arm.value += v;
            arm.visits += 1;
        }
    }
    for arm in &mut result {
        arm.value /= arm.visits.max(1) as f64;
    }
    debug_assert_eq!(result.len(), n);
    result
}
struct Arm {
    action: Action,
    visits: u32,
    total: [f64; 5],
    prior: f64,
}
struct Node {
    visits: u32,
    arms: Vec<Arm>,
}
fn key(o: &Observation) -> Vec<u8> {
    // Actor-observation key: intentionally omit their own hidden hand, unknown secrets, deck order and RNG.
    let me = o.viewer.unwrap();
    let mut k = vec![
        me as u8,
        o.minimum,
        o.legal_actions.contains(&Action::Stop) as u8,
        o.deck_count as u8,
    ];
    k.extend(o.board);
    for (i, p) in o.players.iter().enumerate() {
        k.push(p.hp);
        k.extend(p.score.to_le_bytes());
        k.extend([p.hand_count, p.secret_count as u8]);
        if i != me {
            k.extend(p.hand.as_deref().unwrap_or_default());
        } else {
            k.extend(p.secrets.as_deref().unwrap_or_default());
        }
        k.push(255);
    }
    k.extend(o.secret_slots.iter().map(|&s| s as u8));
    k
}
pub fn tree(o: &Observation, b: &Belief, rng: &mut Rng, iterations: u32) -> Vec<Estimate> {
    tree_impl(o, b, rng, iterations, false)
}
pub fn belief_tree(o: &Observation, b: &Belief, rng: &mut Rng, iterations: u32) -> Vec<Estimate> {
    tree_impl(o, b, rng, iterations, true)
}
fn tree_impl(
    o: &Observation,
    b: &Belief,
    rng: &mut Rng,
    iterations: u32,
    exact: bool,
) -> Vec<Estimate> {
    let mut nodes: HashMap<Vec<u8>, Node> = HashMap::new();
    let root = key(o);
    for _ in 0..iterations.max(16) {
        let mut g = determinize(o, b, rng).unwrap();
        let mut path = vec![];
        let mut public_path = 0u64;
        let mut memories: Vec<_> = if exact {
            (0..g.players.len())
                .map(|s| {
                    if s == o.turn {
                        b.clone()
                    } else {
                        Belief::new(&g.observe(Some(s))).unwrap()
                    }
                })
                .collect()
        } else {
            vec![]
        };
        for depth in 0..90 {
            if matches!(g.phase, Phase::RoundEnd | Phase::Finished) {
                break;
            }
            let view = g.observe(Some(g.turn));
            let mut k = key(&view);
            // Keep distinct public action/outcome histories separate, including failed guesses.
            if depth > 0 {
                k.extend(public_path.to_le_bytes());
            }
            let probs = if exact {
                memories[g.turn].probabilities()
            } else if depth == 0 {
                b.probabilities()
            } else {
                prior(&view)
            };
            let fresh = !nodes.contains_key(&k);
            let node = nodes.entry(k.clone()).or_insert_with(|| {
                let scores = tactical_values(&view, &probs);
                let max = scores.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max);
                let sum: f64 = scores.iter().map(|x| ((x.1 - max) * 1.8).exp()).sum();
                Node {
                    visits: 0,
                    arms: scores
                        .into_iter()
                        .map(|(action, v)| Arm {
                            action,
                            visits: 0,
                            total: [0.0; 5],
                            prior: ((v - max) * 1.8).exp() / sum,
                        })
                        .collect(),
                }
            });
            let actor = g.turn;
            let index = node
                .arms
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    let score = |a: &Arm| {
                        let q = if a.visits == 0 {
                            0.25
                        } else {
                            a.total[actor] / a.visits as f64
                        };
                        q + 1.0 * a.prior * ((node.visits + 1) as f64).sqrt()
                            / (a.visits + 1) as f64
                    };
                    score(a).total_cmp(&score(b))
                })
                .unwrap()
                .0;
            let action = node.arms[index].action.clone();
            path.push((k, index));
            g.step(actor, action.clone()).unwrap();
            if exact {
                for (s, m) in memories.iter_mut().enumerate() {
                    m.update(&g.observe(Some(s))).unwrap();
                }
            }
            public_path = public_path
                .wrapping_mul(0x100000001b3)
                .wrapping_add(crate::policy::action_id(&action) as u64 + 1);
            public_path = public_path.wrapping_mul(31).wrapping_add(
                g.last_transition
                    .as_ref()
                    .and_then(|t| t.success)
                    .map(|s| s as u64 + 1)
                    .unwrap_or(0),
            );
            if fresh {
                break;
            }
        }
        let value = if matches!(g.phase, Phase::RoundEnd | Phase::Finished) {
            outcome(&g)
        } else if exact {
            crate::policy::rollout_exact(g, memories)
        } else {
            rollout(g)
        };
        for (k, i) in path {
            let node = nodes.get_mut(&k).unwrap();
            node.visits += 1;
            let arm = &mut node.arms[i];
            arm.visits += 1;
            for (s, &v) in value.iter().enumerate() {
                arm.total[s] += v;
            }
        }
    }
    nodes
        .remove(&root)
        .unwrap()
        .arms
        .into_iter()
        .map(|a| Estimate {
            action: a.action,
            visits: a.visits,
            value: if a.visits > 0 {
                a.total[o.turn] / a.visits as f64
            } else {
                0.0
            },
        })
        .collect()
}

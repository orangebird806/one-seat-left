//! Conservative public-belief lookahead with paired sampled worlds and a neural leaf value.
use crate::{
    Agent,
    features::{self, Features},
    neural::Network,
    policy,
    rng::Rng,
};
use magician_engine::{Game, Observation, Phase};

fn potential(g: &Game, me: usize) -> f64 {
    let p = &g.players[me];
    let others = g
        .players
        .iter()
        .enumerate()
        .filter(|(s, _)| *s != me)
        .map(|(_, p)| p.score as f64)
        .sum::<f64>()
        / (g.players.len() - 1) as f64;
    0.12 * (p.score as f64 - others) + 0.02 * (p.hp as f64 - 3.) + 0.04 * p.secrets.len() as f64
}
fn observe(g: &Game, agents: &mut [Agent]) {
    for (s, a) in agents.iter_mut().enumerate() {
        a.observe(&g.observe(Some(s))).unwrap();
    }
}
fn value(mut g: Game, mut agents: Vec<Agent>, me: usize, network: &Network) -> f64 {
    observe(&g, &mut agents);
    for _ in 0..(if network.lookahead_terminal { 4096 } else { 64 }) {
        if g.phase == Phase::Finished {
            return if g.winners.contains(&me) {
                1. / g.winners.len() as f64
            } else {
                0.
            };
        }
        if g.phase == Phase::RoundEnd {
            g.step(g.turn, magician_engine::Action::NextRound).unwrap();
            observe(&g, &mut agents);
            continue;
        }
        let actor = g.turn;
        let o = g.observe(Some(actor));
        let d = agents[actor].base_decision(&o).unwrap();
        let f = features::encode(&o, &agents[actor], &d);
        if actor == me && !network.lookahead_terminal {
            return (network.forward(&f).1 as f64
                + potential(&g, me)
                + 1. / g.players.len() as f64)
                .clamp(0., 1.);
        }
        g.step(actor, features::action(network.best(&f)).unwrap())
            .unwrap();
        observe(&g, &mut agents);
    }
    policy::outcome(&g)[me]
}
pub fn choose(o: &Observation, agent: &mut Agent, network: &Network, f: &Features) -> usize {
    let base = network.best(f);
    if o.phase != Phase::Playing || f.mask.iter().filter(|&&m| m > 0).count() < 2 {
        return base;
    }
    if o.players.iter().map(|p| p.score).max().unwrap_or(0) < network.lookahead_min_score {
        return base;
    }
    let (logits, _) = network.forward(f);
    let mut ids: Vec<usize> = (0..14).filter(|&i| f.mask[i] > 0 && i != base).collect();
    ids.sort_by(|&a, &b| logits[b].total_cmp(&logits[a]));
    ids.truncate(1);
    if f.teacher != base && !ids.contains(&f.teacher) {
        ids.push(f.teacher);
    }
    let mut candidates = vec![base];
    candidates.extend(ids);
    let belief = agent.belief.as_ref().unwrap().clone();
    let mut rng = Rng(agent.rng.next());
    let mut sums = vec![0.; candidates.len()];
    let mut squares = vec![0.; candidates.len()];
    for _ in 0..network.lookahead_samples {
        let world = policy::determinize(o, &belief, &mut rng).unwrap();
        let mut agents: Vec<Agent> = (0..o.players.len())
            .map(|s| {
                if s == o.turn {
                    agent.clone()
                } else {
                    crate::neural::base_agent(rng.next())
                }
            })
            .collect();
        observe(&world, &mut agents);
        let mut values = vec![];
        for &id in &candidates {
            let mut g = world.clone();
            g.step(o.turn, features::action(id).unwrap()).unwrap();
            values.push(value(g, agents.clone(), o.turn, network));
        }
        for i in 1..candidates.len() {
            let delta = values[i] - values[0];
            sums[i] += delta;
            squares[i] += delta * delta;
        }
    }
    let n = network.lookahead_samples as f64;
    let mut chosen = base;
    let mut best = 0.01;
    for i in 1..candidates.len() {
        let mean = sums[i] / n;
        let se = ((squares[i] / n - mean * mean).max(0.) / (n - 1.).max(1.)).sqrt();
        let prior =
            network.lookahead_prior as f64 * (logits[base] - logits[candidates[i]]).max(0.) as f64;
        let lower = mean - network.lookahead_confidence as f64 * se - prior;
        if lower > best {
            best = lower;
            chosen = candidates[i];
        }
    }
    chosen
}

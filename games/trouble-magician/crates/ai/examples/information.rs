//! For each changed move, measure how strongly each message favors the
//! receiver's actual hand under a different reader. Score the same step with
//! choice likelihood disabled to subtract the ordinary physical evidence.
//! information FILE.jsonl DEALS WORKERS POLICY
#[allow(dead_code)] // Only replay memories and predictions are needed here.
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::{Bot, Entry};
use magician_ai::{
    features,
    insight::{disguise, observer::Observer},
};
use magician_engine::{Game, Phase};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader},
};

const PENALTIES: [f64; 3] = [0.002, 0.0055, 0.011];

#[derive(Default, Serialize, Clone, Copy)]
struct Score {
    changed: usize,
    estimated_cost: f64,
    base_log_gain: f64,
    modified_log_gain: f64,
    probability_change: f64,
    brier_change: f64,
    brier_paired: f64,
}

fn receive(game: &Game, listener: &Bot<'_>, id: usize) -> [f64; 4] {
    let mut g = game.clone();
    g.step(g.turn, features::action(id).unwrap()).unwrap();
    let target = (game.turn + 1) % 4;
    let before_secret = (g.phase == Phase::ChooseSecret).then(|| g.observe(Some(target)));
    if before_secret.is_some() {
        g.step(g.turn, g.legal_actions(g.turn)[0].clone()).unwrap();
    }
    if g.result.is_some() {
        return [0.; 4];
    }
    let observation = g.observe(Some(target));
    // The hidden hand is touched only in this scorekeeper.
    let truth = g.players[target].hand;
    let summarize = |neutral| {
        let mut agent = listener.clone();
        if let Some(owl) = &before_secret {
            agent.observe_control(owl, neutral);
            agent.observe(&observation);
        } else {
            agent.observe_control(&observation, neutral);
        }
        let b = agent.agent.belief.as_ref().unwrap();
        let probability = b
            .hypotheses
            .iter()
            .find(|h| h.hand == truth)
            .unwrap()
            .weight;
        let guess = b.probabilities();
        let error = (1..=8)
            .map(|k| (guess[k] - f64::from(truth[k] > 0)).powi(2))
            .sum::<f64>()
            / 8.;
        (probability, error)
    };
    let (answer, error) = summarize(false);
    let (control, noise) = summarize(true);
    [
        answer.ln() - control.ln(),
        answer - control,
        error - noise,
        error,
    ]
}

fn score(r: &round4::Record, policy: &Entry, model: &Observer) -> (u64, usize, [Score; 3]) {
    let mut bots: Vec<_> = (0..4).map(|i| policy.spawn(16451 + i)).collect();
    let mut totals = [Score::default(); 3];
    let mut count = 0;
    r.replay(|g, _, _| {
        for (i, b) in bots.iter_mut().enumerate() {
            b.observe(&g.observe(Some(i)));
        }
        if g.phase != Phase::Playing {
            return;
        }
        let me = g.turn;
        let actor = &bots[me];
        let o = g.observe(Some(me));
        let adjusted = actor.decision_belief(&o);
        let belief = adjusted
            .as_ref()
            .unwrap_or_else(|| actor.agent.belief.as_ref().unwrap());
        let plan = actor.plan(&o, belief, policy.search.unwrap());
        let picks = disguise::choices(&o, belief, &actor.observer, model, &plan, PENALTIES);
        count += 1;
        if picks.iter().all(|&i| i == plan.choice) {
            return;
        }
        let listener = &bots[(me + 1) % 4];
        let base = receive(g, listener, plan.choice);
        let mut cache = [None; 9];
        for (i, &pick) in picks.iter().enumerate() {
            if pick == plan.choice {
                continue;
            }
            let branch = *cache[pick].get_or_insert_with(|| receive(g, listener, pick));
            let cost = plan.values[plan.choice] - plan.values[pick];
            assert!(cost >= -1.0e-9 && cost <= 4. * PENALTIES[i] + 1.0e-9);
            assert!(o.legal_actions.contains(&features::action(pick).unwrap()));
            let s = &mut totals[i];
            s.changed += 1;
            s.estimated_cost += cost;
            s.base_log_gain += base[0];
            s.modified_log_gain += branch[0];
            s.probability_change += branch[1] - base[1];
            s.brier_change += branch[2] - base[2];
            s.brier_paired += branch[3] - base[3];
        }
    });
    (r.seed, count, totals)
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let games: usize = args[2].parse().unwrap();
    let workers: usize = args[3].parse().unwrap();
    let policy = &Entry::new(&args[4], 4);
    let path = std::env::var("TM_OBSERVER3").unwrap();
    let model = &Observer::load(&fs::read(path).unwrap()).unwrap();
    let mut records = BufReader::new(File::open(&args[1]).unwrap())
        .lines()
        .take(games);
    let mut total = 0;
    loop {
        let batch = records
            .by_ref()
            .take(workers * 20)
            .map(|line| serde_json::from_str::<round4::Record>(&line.unwrap()).unwrap())
            .collect::<Vec<_>>();
        if batch.is_empty() {
            break;
        }
        std::thread::scope(|s| {
            let tasks: Vec<_> = batch
                .chunks(20)
                .map(|group| {
                    s.spawn(move || {
                        group
                            .iter()
                            .map(|r| score(r, policy, model))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for task in tasks {
                for row in task.join().unwrap() {
                    println!("{}", serde_json::to_string(&row).unwrap());
                }
            }
        });
        total += batch.len();
        eprintln!("{total}/{games} checked matches");
    }
    assert_eq!(total, games);
}

//! Measure the effect of pruning with *identical* beliefs and leaf evaluator.
//! This is a sensitivity check, not a game-theoretic oracle. The reference
//! itself is a finite approximation. Run one seat per recorded game.
//! planning_check FILE.jsonl GAMES POLICY [--inspect|--focused]
#[allow(dead_code)]
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::Entry;
use magician_ai::insight::turn::Limits;
use magician_engine::Phase;
use serde::Serialize;
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

#[derive(Default, Serialize)]
struct Comparison {
    changed: u32,
    near_finish_changed: u32,
    leaves: u64,
    sum_loss: f64,
    max_loss: f64,
    loss_over_one_point: u32,
}

fn check(r: round4::Record, policy: &Entry, limits: &[Limits], inspect: bool) {
    let n = r.styles.len();
    let seat = (r.seed % n as u64) as usize;
    let mut bot = policy.spawn(53491 + seat as u64);
    let mut results: Vec<_> = limits.iter().map(|_| Comparison::default()).collect();
    let mut decisions = 0;
    let mut near_finish = 0;
    r.replay(|g, _, _| {
        let o = g.observe(Some(seat));
        bot.observe(&o);
        if g.turn != seat || g.phase != Phase::Playing || o.legal_actions.len() < 2 {
            return;
        }
        decisions += 1;
        let late = o
            .players
            .iter()
            .any(|p| p.score + p.secret_count as u32 >= 5);
        near_finish += u32::from(late);
        let adjusted = bot.decision_belief(&o);
        let b = adjusted
            .as_ref()
            .unwrap_or_else(|| bot.agent.belief.as_ref().unwrap());
        let plans: Vec<_> = limits.iter().map(|&limit| bot.plan(&o, b, limit)).collect();
        let reference = plans.last().unwrap();
        let best = reference.values[reference.choice];
        let gap = best - reference.values[plans[1].choice];
        if inspect && gap > 0.01 {
            let old = limits[1];
            let fine = *limits.last().unwrap();
            let alternatives = [
                old,
                Limits {
                    threshold: fine.threshold,
                    ..old
                },
                Limits {
                    reveal: fine.reveal,
                    ..old
                },
                Limits {
                    cutoff: fine.cutoff,
                    ..old
                },
                Limits { reveal: 2., ..old },
                fine,
            ];
            let values = alternatives.map(|option| {
                let plan = bot.plan(&o, b, option);
                (
                    plan.choice,
                    plan.values[plans[1].choice],
                    plan.values[reference.choice],
                )
            });
            eprintln!(
                "{}",
                serde_json::json!({
                    "seed": r.seed, "sequence": o.sequence, "hand_size": b.hand_count,
                    "before": plans[1].choice, "after": reference.choice, "gap": gap,
                    "chance": b.probabilities(), "diagnostics": values
                })
            );
        }
        for (stats, plan) in results.iter_mut().zip(&plans) {
            stats.leaves += u64::from(plan.visits.iter().sum::<u32>());
            if plan.choice != reference.choice {
                stats.changed += 1;
                stats.near_finish_changed += u32::from(late);
                let loss = best - reference.values[plan.choice];
                assert!((0. ..=1.000001).contains(&loss));
                stats.sum_loss += loss;
                stats.max_loss = stats.max_loss.max(loss);
                stats.loss_over_one_point += u32::from(loss > 0.01);
            }
        }
    });
    let row = (r.seed, decisions, near_finish, results);
    println!("{}", serde_json::to_string(&row).unwrap());
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let games: usize = args[2].parse().unwrap();
    let limits = |threshold, reveal, cutoff| Limits {
        threshold,
        reveal,
        cutoff,
        ..Limits::default()
    };
    let reference = limits(0.0005, 0.015, 0.);
    let follow = |l: Limits| Limits {
        follow_reveal: true,
        ..l
    };
    let settings = if args.get(4).is_some_and(|s| s == "--focused") {
        [
            follow(Limits::default()),
            follow(limits(0.025, 0.16, 0.04)),
            follow(limits(0.016, 0.16, 0.04)),
            follow(limits(0.01, 0.12, 0.025)),
            reference,
        ]
    } else {
        [
            limits(0.06, 0.55, 0.12),
            Limits::default(),
            limits(0.008, 0.135, 0.02),
            limits(0.002, 0.04, 0.005),
            reference,
        ]
    };
    let mut records = BufReader::new(File::open(&args[1]).unwrap()).lines();
    let policy = Entry::new(&args[3], 4);
    for _ in 0..games {
        let r: round4::Record = serde_json::from_str(&records.next().unwrap().unwrap()).unwrap();
        assert_eq!(r.styles.len(), 4);
        check(
            r,
            &policy,
            &settings,
            args.get(4).is_some_and(|s| s == "--inspect"),
        );
    }
}

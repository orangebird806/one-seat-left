//! Reproducible blocked arena with disjoint deal seeds and per-seat RNGs.
//! r4_arena POLICIES GAMES SEED WORKERS, or batched JSONL on stdin.
#[path = "round4/entrant.rs"]
mod entrant;
#[path = "round4/paired_call.rs"]
mod paired_call;
mod round4;
use entrant::Entry;
use magician_engine::{Action, Phase};
use paired_call::Pair;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io::BufRead, time::Instant};

#[derive(Default, Clone, Serialize)]
struct Stats {
    wins: f64,
    actions: u64,
    casts: u64,
    hits: u64,
    failed_repeats: u64,
    stops: u64,
    deaths: u64,
    owl: u64,
    clears: u64,
    kills: u64,
    points: u64,
    nanos: u64,
    obs_nanos: u64,
    intentional_dragons: u64,
    bluffed_before_win: u64,
    answered_dragon: u64,
    ordinary_choices: u64,
    concealed: u64,
}

fn play(
    seed: u64,
    offset: usize,
    policies: &[Entry],
    stats: &mut [Stats],
    audit: Option<&mut Vec<Pair>>,
) -> Vec<f64> {
    let n = policies.len();
    let mut g = round4::start(n, seed);
    let mut bots: Vec<_> = (0..n)
        .map(|s| {
            let stream =
                seed.wrapping_mul(0xb5bd_7071_fc39_2e4f) ^ ((s as u64 + 1) * 941995 + 519595811);
            policies[(s + offset) % n].spawn(stream)
        })
        .collect();
    let mut miss = vec![None; n];
    let mut bluffed = None;
    let mut pair = None;
    while g.phase != Phase::Finished {
        let mut compare = false;
        let actor = g.turn;
        let mut act = None;
        for (i, bot) in bots.iter_mut().enumerate() {
            let stat = &mut stats[(i + offset) % n];
            let o = g.observe(Some(i));
            let start = Instant::now();
            bot.observe(&o);
            stat.obs_nanos += start.elapsed().as_nanos() as u64;
            if actor == i {
                let start = Instant::now();
                act = Some(bot.act(&o));
                stat.nanos += start.elapsed().as_nanos() as u64;
                stat.actions += 1;
                if audit.is_some()
                    && (actor + offset).is_multiple_of(n)
                    && let Some(changed) = bot.concealed
                {
                    stat.ordinary_choices += 1;
                    stat.concealed += u64::from(changed);
                }
                if bluffed.take() == Some(actor) {
                    stat.bluffed_before_win += 1;
                    stat.answered_dragon += u64::from(act == Some(Action::Cast { spell: 1 }));
                }
                if act == Some(Action::Cast { spell: 1 })
                    && o.players
                        .iter()
                        .any(|p| p.hand.as_ref().is_some_and(|h| h.contains(&1)))
                {
                    stat.intentional_dragons += 1;
                    compare =
                        audit.is_some() && pair.is_none() && (actor + offset).is_multiple_of(n);
                    let next = (i + 1) % n;
                    let target = &o.players[next];
                    if p_critical(&o, next) && target.hand.as_ref().unwrap().contains(&1) {
                        bluffed = Some(next);
                    }
                }
            }
        }
        let a = act.unwrap();
        if compare {
            pair = Some(Pair::start(seed, offset, &g, &bots));
        }
        g.step(actor, a.clone()).unwrap();
        assert!(g.sequence < 20000);
        let stat = &mut stats[(actor + offset) % n];
        match a {
            Action::Cast { spell } => {
                stat.casts += 1;
                if g.last_transition.as_ref().unwrap().success == Some(true) {
                    stat.hits += 1;
                    miss[actor] = None;
                } else {
                    stat.failed_repeats += u64::from(miss[actor] == Some(spell));
                    miss[actor] = Some(spell);
                }
            }
            Action::TakeSecret { .. } => stat.owl += 1,
            Action::NextRound => miss.fill(None),
            Action::Stop => stat.stops += 1,
        }
        if let Some(result) = &g.result {
            if result.reason == "empty_hand" {
                stat.clears += 1;
            }
            if result.reason == "knockout" {
                stat.kills += 1;
            }
            for (i, p) in g.players.iter().enumerate() {
                if p.hp == 0 {
                    stats[(i + offset) % n].deaths += 1;
                }
            }
        }
    }
    if let Some(mut case) = pair {
        case.enabled = g.winners.iter().map(|s| (s + offset) % n).collect();
        audit.unwrap().push(case);
    }
    let mut wins = vec![0.; n];
    for s in g.winners.iter().copied() {
        let label = (s + offset) % n;
        wins[label] += 1. / g.winners.len() as f64;
        stats[label].wins += 1. / g.winners.len() as f64;
    }
    for (i, p) in g.players.iter().enumerate() {
        stats[(i + offset) % n].points += p.score as u64;
    }
    wins
}

fn p_critical(o: &magician_engine::Observation, next: usize) -> bool {
    let target = &o.players[next];
    o.players[o.turn].hp > 3
        && target.score + target.secret_count as u32 >= 5
        && (target.hand_count == 1
            || o.players
                .iter()
                .enumerate()
                .any(|(i, p)| i != next && p.hp <= 3))
}

#[derive(Deserialize, Serialize)]
struct Job {
    policies: Vec<String>,
    games: usize,
    seed: u64,
    workers: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paired_calls: Option<bool>,
}

fn run(job: Job) -> Value {
    let n = job.policies.len();
    assert!(
        (2..=5).contains(&n) && job.games > 0 && job.games.is_multiple_of(n) && job.workers > 0
    );
    let entries: Vec<_> = job.policies.iter().map(|s| Entry::new(s, n)).collect();
    let audit = job.paired_calls == Some(true);
    if audit {
        assert_eq!(n, 4);
        assert!(matches!(
            job.policies[0].as_str(),
            "expert" | "expectimax-v4"
        ));
    }
    let start = Instant::now();
    let mut blocks = vec![];
    let mut cases = vec![];
    let mut parts = vec![];
    std::thread::scope(|scope| {
        let mut threads = vec![];
        let count = job.games / n;
        for w in 0..job.workers {
            let entries = &entries;
            let job = &job;
            threads.push(scope.spawn(move || {
                let mut stats = vec![Stats::default(); n];
                let mut blocks = vec![];
                let mut pairs = vec![];
                for b in (w..count).step_by(job.workers) {
                    let seed = job.seed + b as u64;
                    let mut row = vec![0.; n];
                    for offset in 0..n {
                        let result = play(
                            seed,
                            offset,
                            entries,
                            &mut stats,
                            audit.then_some(&mut pairs),
                        );
                        for i in 0..n {
                            row[i] += result[i] / n as f64;
                        }
                    }
                    blocks.push((b, row));
                }
                (blocks, stats, pairs)
            }));
        }
        for t in threads {
            let (rows, stats, pairs) = t.join().unwrap();
            blocks.extend(rows);
            parts.push(stats);
            cases.extend(pairs);
        }
    });
    blocks.sort_unstable_by_key(|(b, _)| *b);
    let shares: Vec<_> = (0..n)
        .map(|i| blocks.iter().map(|(_, r)| r[i]).sum::<f64>() / blocks.len() as f64)
        .collect();
    let stats: Vec<_> = (0..n)
        .map(|i| {
            let mut v = json!({});
            for part in &parts {
                let s = json!(part[i]);
                for (k, x) in s.as_object().unwrap() {
                    v[k] = json!(v[k].as_f64().unwrap_or(0.) + x.as_f64().unwrap());
                }
            }
            v
        })
        .collect();
    let mut data = json!({"job":job,"shares":shares,"seconds":start.elapsed().as_secs_f64(),"stats":stats,
        "blocks":blocks.into_iter().map(|(_,row)|row).collect::<Vec<_>>()});
    if audit {
        cases.sort_unstable_by_key(|c| (c.seed, c.offset));
        data["paired_calls"] = json!(cases);
    }
    data
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.len() == 1 {
        for line in std::io::stdin().lock().lines() {
            println!("{}", run(serde_json::from_str(&line.unwrap()).unwrap()));
        }
    } else {
        println!(
            "{}",
            run(Job {
                policies: args[1].split(',').map(String::from).collect(),
                games: args[2].parse().unwrap(),
                seed: args[3].parse().unwrap(),
                workers: args[4].parse().unwrap(),
                paired_calls: None,
            })
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_change_keeps_both_histories_local_to_the_seat() {
        let entry = Entry::new("change:apprentice-v1>tactician-v1", 4);
        let simple = Entry::new("apprentice-v1", 4);
        let tactical = Entry::new("tactician-v1", 4);
        let mut differed = [false; 2];
        for seed in 100..104 {
            let mut game = round4::start(4, seed);
            let mut players: Vec<_> = (0..4)
                .map(|i| (entry.spawn(i), simple.spawn(i), tactical.spawn(i)))
                .collect();
            while game.phase != Phase::Finished {
                let actor = game.turn;
                for (i, (both, early, late)) in players.iter_mut().enumerate() {
                    let o = game.observe(Some(i));
                    both.observe(&o);
                    early.observe(&o);
                    late.observe(&o);
                }
                let o = game.observe(Some(actor));
                let (both, early, late) = &mut players[actor];
                let switched = o.players.iter().any(|p| p.score >= 4);
                let first = early.act(&o);
                let second = late.act(&o);
                differed[usize::from(switched)] |= first != second;
                let action = both.act(&o);
                assert_eq!(action, if switched { second } else { first });
                game.step(actor, action).unwrap();
            }
        }
        assert_eq!(differed, [true, true]);
    }
}

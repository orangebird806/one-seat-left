use magician_ai::{Agent, Version};
use magician_engine::{Game, Observation, Phase};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    LoadNetwork {
        path: String,
        seed: u64,
    },
    SnapshotNetwork,
    RestoreNetwork {
        agent: Box<Agent>,
        network: Box<magician_ai::neural::Network>,
    },
    Reset {
        version: Version,
        seed: u64,
        #[serde(default)]
        budget: u32,
    },
    Observe {
        observation: Observation,
    },
    Decide {
        observation: Observation,
    },
    Snapshot,
    Restore {
        agent: Box<Agent>,
    },
}
fn command(
    agent: &mut Agent,
    network: &mut Option<magician_ai::neural::Network>,
    c: Command,
) -> Result<Value, String> {
    match c {
        Command::LoadNetwork { path, seed } => {
            *network = Some(magician_ai::neural::Network::load(&path)?);
            *agent = magician_ai::neural::base_agent(seed);
            Ok(json!({"ok":true,"model":network.as_ref().unwrap().id}))
        }
        Command::SnapshotNetwork => Ok(json!({"agent":agent,"network":network})),
        Command::RestoreNetwork {
            agent: a,
            network: n,
        } => {
            n.validate()?;
            if a.version != Version::Champion3 {
                return Err("Network feature schema requires planner-v3 memory".into());
            }
            *agent = *a;
            *network = Some(*n);
            Ok(json!({"ok":true}))
        }
        Command::Reset {
            version,
            seed,
            budget,
        } => {
            *agent = Agent::new(
                version,
                seed,
                if budget == 0 {
                    version.default_budget()
                } else {
                    budget
                },
            );
            *network = None;
            Ok(json!({"ok":true}))
        }
        Command::Observe { observation } => {
            agent.observe(&observation)?;
            Ok(json!({"ok":true}))
        }
        Command::Decide { observation } => Ok(json!(if let Some(n) = network {
            magician_ai::neural::decide(agent, n, &observation)?
        } else {
            agent.decide(&observation)?
        })),
        Command::Snapshot => Ok(json!(agent)),
        Command::Restore { agent: a } => {
            *agent = *a;
            *network = None;
            Ok(json!({"ok":true}))
        }
    }
}
fn version(s: &str, players: usize) -> Version {
    if s.starts_with("nn:") {
        return Version::Champion3;
    }
    Version::try_from(s.to_owned())
        .expect("known policy")
        .for_players(players)
}
fn arena(args: &[String]) {
    let names: Vec<_> = args
        .first()
        .map(String::as_str)
        .unwrap_or("expert,normal")
        .split(',')
        .collect();
    assert!((2..=5).contains(&names.len()));
    let networks: Vec<_> = names
        .iter()
        .map(|name| {
            if let Some(path) = name.strip_prefix("nn:") {
                Some(magician_ai::neural::Network::load(path).expect("load NN checkpoint"))
            } else if version(name, names.len()) == Version::PreviousExpert {
                magician_ai::neural::promoted_network(names.len())
            } else {
                None
            }
        })
        .collect();
    let games: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100);
    let budget: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let seed: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10000);
    assert!(
        games > 0 && games.is_multiple_of(names.len()),
        "games must be a positive multiple of policy count"
    );
    let mut wins = vec![0.0; names.len()];
    let mut scores = vec![0u64; names.len()];
    let mut decisions = vec![0u64; names.len()];
    let mut latency = vec![0.0; names.len()];
    let mut overrides = vec![0u64; names.len()];
    let mut configurations = vec![];
    let mut blocks: Vec<Vec<f64>> = vec![];
    let mut block = vec![0.0; names.len()];
    let start = std::time::Instant::now();
    for match_id in 0..games {
        // Rotate policy seats while reusing deals for each rotation block.
        let offset = match_id % names.len();
        let mut g = Game::new(names.len(), seed + (match_id / names.len()) as u64, 0).unwrap();
        g.record_events = false;
        g.events.clear();
        let mut agents: Vec<_> = (0..names.len())
            .map(|seat| {
                let label = (seat + offset) % names.len();
                if networks[label].is_some() {
                    return magician_ai::neural::base_agent(seed ^ ((match_id * 13 + seat) as u64));
                }
                let v = version(names[label], names.len());
                Agent::new(
                    v,
                    seed ^ ((match_id * 13 + seat) as u64),
                    if budget == 0 {
                        v.default_budget()
                    } else {
                        budget
                    },
                )
            })
            .collect();
        if let Some(path) = args.get(4) {
            assert!(
                networks[0].is_none(),
                "NN teacher configuration is frozen; cannot override weights"
            );
            let w: magician_ai::policy::Weights =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            for (seat, a) in agents.iter_mut().enumerate() {
                if (seat + offset) % names.len() == 0 {
                    a.weights = w.clone();
                }
            }
        }
        if match_id == 0 {
            configurations = agents
                .iter()
                .enumerate()
                .map(|(i,a)| {
                    let mut c = json!({"version":a.version.id(),"budget":a.budget,"weights":a.weights});
                    if let Some(n) = &networks[i] {
                        c["network"] = json!({"id":n.id,"schema":n.schema,"hidden_widths":n.hidden.iter().map(|l|l.bias.len()).collect::<Vec<_>>()});
                    }
                    c
                })
                .collect::<Vec<_>>();
        }
        for (s, a) in agents.iter_mut().enumerate() {
            a.observe(&g.observe(Some(s))).unwrap();
        }
        let mut steps = 0;
        while g.phase != Phase::Finished {
            steps += 1;
            assert!(steps < 20000);
            let actor = g.turn;
            let label = (actor + offset) % names.len();
            let o = g.observe(Some(actor));
            let mut neural_elapsed = 0.;
            let d = if let Some(net) = &networks[label] {
                // Compare to the same public-memory teacher without advancing its RNG twice.
                let teacher = agents[actor].clone().decide(&o).unwrap().action;
                let started = std::time::Instant::now();
                let d = magician_ai::neural::decide(&mut agents[actor], net, &o).unwrap();
                neural_elapsed = started.elapsed().as_secs_f64() * 1000.;
                overrides[label] += u64::from(d.action != teacher);
                d
            } else {
                agents[actor].decide(&o).unwrap()
            };
            decisions[label] += 1;
            latency[label] += if networks[label].is_some() {
                neural_elapsed
            } else {
                d.elapsed_ms
            };
            g.step(actor, d.action).unwrap();
            for (s, a) in agents.iter_mut().enumerate() {
                a.observe(&g.observe(Some(s))).unwrap();
            }
        }
        for &s in &g.winners {
            wins[(s + offset) % names.len()] += 1.0 / g.winners.len() as f64;
            block[(s + offset) % names.len()] += 1.0 / (g.winners.len() * names.len()) as f64;
        }
        if offset == names.len() - 1 {
            blocks.push(block);
            block = vec![0.0; names.len()];
        }
        for (s, p) in g.players.iter().enumerate() {
            scores[(s + offset) % names.len()] += p.score as u64;
        }
        if (match_id + 1) % 20 == 0 {
            eprintln!("{}/{} matches", match_id + 1, games);
        }
    }
    let intervals = bootstrap(&blocks);
    println!(
        "{}",
        json!({"games":games,"seed":seed,"budget":budget,"configurations":configurations,"protocol":"cyclic seat rotation; fixed first seat 0; common seed per rotation block","rotation_block_win_shares":if std::env::var_os("ARENA_RECORD_BLOCKS").is_some(){Some(&blocks)}else{None},"seconds":start.elapsed().as_secs_f64(),"policies":names.iter().enumerate().map(|(i,name)|{
        let p=wins[i]/games as f64;json!({"version":networks[i].as_ref().filter(|_|name.starts_with("nn:")).map(|n|format!("residual-nn-v1/{}",n.id)).unwrap_or_else(||version(name, names.len()).id()),"win_share":p,"wins":wins[i],"standard_error":(p*(1.0-p)/games as f64).sqrt(),"paired_bootstrap_ci95":intervals[i],"rotation_blocks":blocks.len(),"mean_score":scores[i] as f64/games as f64,"mean_decision_ms":latency[i]/decisions[i].max(1) as f64,"decisions":decisions[i],"teacher_overrides":overrides[i]})}).collect::<Vec<_>>()})
    );
}
fn bootstrap(blocks: &[Vec<f64>]) -> Vec<[f64; 2]> {
    // Resample entire seat-rotation blocks, not correlated individual matches.
    let n = blocks[0].len();
    let mut samples = vec![Vec::with_capacity(2000); n];
    let mut state = 0x51a7c0de12345678u64;
    for _ in 0..2000 {
        let mut sum = vec![0.0; n];
        for _ in blocks {
            state = state.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^= z >> 31;
            for (v, x) in sum.iter_mut().zip(&blocks[z as usize % blocks.len()]) {
                *v += x;
            }
        }
        for (s, x) in samples.iter_mut().zip(sum) {
            s.push(x / blocks.len() as f64);
        }
    }
    samples
        .into_iter()
        .map(|mut s| {
            s.sort_by(f64::total_cmp);
            [s[49], s[1949]]
        })
        .collect()
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("learn-env") {
        magician_ai::learning_env::serve();
        return;
    }
    if args.first().map(String::as_str) == Some("selfplay") {
        selfplay(&args[1..]);
        return;
    }
    if args.first().map(String::as_str) == Some("arena") {
        arena(&args[1..]);
        return;
    }
    let mut agent = Agent::difficulty("expert", 1);
    let mut network = None;
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let result = line
            .map_err(|e| e.to_string())
            .and_then(|l| serde_json::from_str::<Command>(&l).map_err(|e| e.to_string()))
            .and_then(|c| command(&mut agent, &mut network, c));
        let value = match result {
            Ok(v) => v,
            Err(e) => json!({"error":e}),
        };
        if writeln!(out, "{value}").and_then(|_| out.flush()).is_err() {
            break;
        }
    }
}
fn selfplay(args: &[String]) {
    let games: usize = args.first().and_then(|s| s.parse().ok()).unwrap_or(100);
    let path = args
        .get(1)
        .expect("selfplay <games> <new-output.jsonl> [seed] [players]");
    let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(710000);
    let n: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(4);
    assert!((2..=5).contains(&n));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .expect("output must be a NEW file");
    let mut out = io::BufWriter::new(file);
    let template = Agent::difficulty("expert", 0);
    writeln!(out,"{}",json!({"type":"manifest","schema":"magician-selfplay-v1","ruleset":magician_engine::RULESET,"version":template.version.id(),"configuration":{"budget":template.budget,"weights":template.weights},"games":games,"players":n,"seed_metadata_only":seed,"policy_target":"one-hot expert action under its own observation"})).unwrap();
    for game_id in 0..games {
        let mut g = Game::new(n, seed + game_id as u64, game_id % n).unwrap();
        g.record_events = false;
        g.events.clear();
        let mut agents: Vec<_> = (0..n)
            .map(|s| Agent::difficulty("expert", seed ^ ((game_id * 17 + s) as u64)))
            .collect();
        let mut records = vec![];
        for _ in 0..20000 {
            if g.phase == Phase::Finished {
                break;
            }
            for (s, a) in agents.iter_mut().enumerate() {
                a.observe(&g.observe(Some(s))).unwrap();
            }
            let seat = g.turn;
            let o = g.observe(Some(seat));
            let d = agents[seat].decide(&o).unwrap();
            records.push(json!({"type":"decision","game_id":game_id,"seat":seat,"observation":o,"action":d.action,"policy_version":d.version,"policy_target":[{"action":d.action,"probability":1.0}]}));
            g.step(seat, d.action).unwrap();
        }
        assert_eq!(g.phase, Phase::Finished);
        for mut record in records {
            let seat = record["seat"].as_u64().unwrap() as usize;
            record["terminal_reward"] = json!(if g.winners.contains(&seat) {
                1.0 / g.winners.len() as f64
            } else {
                0.0
            });
            writeln!(out, "{record}").unwrap();
        }
    }
    out.flush().unwrap();
    eprintln!("Exported {games} self-play games to {path}");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confidence_resamples_whole_rotation_blocks() {
        let blocks = vec![vec![0.5, 0.5]; 8];
        assert_eq!(bootstrap(&blocks), vec![[0.5, 0.5], [0.5, 0.5]]);
    }
}

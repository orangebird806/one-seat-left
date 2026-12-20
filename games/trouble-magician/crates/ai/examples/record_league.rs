//! Generate a reproducible mixture of frozen baseline opponents for offline modeling.
//! Usage: record_league <output.jsonl> <start-seed> <games> <workers> [four]
mod round4;
use magician_ai::{Agent, Version, neural, policy::action_id};
use magician_engine::Phase;
use round4::{Record, start};
use std::{
    fs::File,
    io::{BufWriter, Write},
};

fn generate(seed: u64, model: &neural::Network, n: usize) -> Record {
    // Randomize styles independently from the engine stream. No opponent IDs are
    // exposed to players. Only the offline action classifier uses style labels.
    let mut state = seed.wrapping_mul(0x3821_c6b5_a45f_471b) ^ 0xd31a_cf09_711a_5d65;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let same = random() % 4 == 0;
    let styles: Vec<u8> = (0..n)
        .map(|_| {
            if same {
                0
            } else {
                match random() % 24 {
                    0 => 4,      // apprentice
                    1..=4 => 3,  // tactician
                    5..=7 => 2,  // planner-v1
                    8..=13 => 1, // planner-v3
                    _ => 0,      // round-3 expert
                }
            }
        })
        .collect();
    let mut agents: Vec<_> = styles
        .iter()
        .map(|&style| {
            let (v, budget) = match style {
                4 => (Version::Apprentice, 1),
                3 => (Version::Tactician, 1),
                2 => (Version::Planner, 2),
                _ => (Version::Champion3, 5),
            };
            Agent::new(v, random(), budget)
        })
        .collect();
    let mut g = start(n, seed);
    let mut actions = Vec::new();
    while g.phase != Phase::Finished {
        let seat = g.turn;
        let o = g.observe(Some(seat));
        for (i, a) in agents.iter_mut().enumerate() {
            if i != seat {
                a.observe(&g.observe(Some(i))).unwrap();
            }
        }
        let d = if styles[seat] == 0 {
            neural::decide(&mut agents[seat], model, &o)
        } else {
            agents[seat].decide(&o)
        }
        .unwrap();
        actions.push(action_id(&d.action) as u8);
        g.step(seat, d.action).unwrap();
        assert!(actions.len() < 20000);
    }
    Record {
        seed,
        styles,
        actions,
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let seed: u64 = args[2].parse().unwrap();
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let four = args.get(5).is_some_and(|flag| flag == "four");
    assert!(games >= workers && workers > 0);
    let mut out = BufWriter::new(File::create_new(&args[1]).unwrap());
    let models: Vec<_> = (2..=5)
        .map(|n| neural::promoted_network(n).unwrap())
        .collect();
    let begin = std::time::Instant::now();
    let mut decisions = 0;
    let mut next = 0;
    while next < games {
        let end = (next + workers * 125).min(games);
        std::thread::scope(|scope| {
            let mut threads = vec![];
            for i in 0..workers {
                let models = &models;
                let a = next + (end - next) * i / workers;
                let b = next + (end - next) * (i + 1) / workers;
                threads.push(scope.spawn(move || {
                    (a..b)
                        .map(|k| {
                            let n = if four { 4 } else { 2 + k % 4 };
                            generate(seed + k as u64, &models[n - 2], n)
                        })
                        .collect::<Vec<_>>()
                }));
            }
            for t in threads {
                for r in t.join().unwrap() {
                    decisions += r.actions.len();
                    serde_json::to_writer(&mut out, &r).unwrap();
                    writeln!(out).unwrap();
                }
            }
        });
        out.flush().unwrap();
        next = end;
        eprintln!(
            "{} / {} games, {} actions in {:.2}s",
            next,
            games,
            decisions,
            begin.elapsed().as_secs_f64()
        );
    }
}

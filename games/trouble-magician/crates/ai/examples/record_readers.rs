//! Offline games from adaptive readers, the old experts and mixtures.
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::Entry;
use magician_ai::policy::action_id;
use magician_engine::{Action, Phase};
use round4::{Record, start};
use std::{
    fs::File,
    io::{BufWriter, Write},
};

fn generate(seed: u64, models: &[Entry], n: usize, second: bool) -> Record {
    let mut state = seed.wrapping_mul(0x3821_c6b5_a45f_471b) ^ 0xd31a_cf09_711a_5d65;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mode = random() % 10;
    let styles: Vec<u8> = if second {
        (0..n)
            .map(|_| match mode {
                0..=2 => 8,
                3 => 9,
                4 => 10,
                5 => {
                    if random() % 3 == 0 {
                        11
                    } else {
                        8
                    }
                }
                6 => {
                    if random() % 2 == 0 {
                        8
                    } else {
                        0
                    }
                }
                7 => {
                    if random() % 2 == 0 {
                        8
                    } else {
                        5
                    }
                }
                _ => match random() % 16 {
                    0..=2 => 0,
                    3 => 1,
                    4 => 2,
                    5 => 3,
                    6 => 5,
                    7..=11 => 8,
                    _ => 12 + (random() % 4) as u8,
                },
            })
            .collect()
    } else {
        (0..n)
            .map(|_| match mode {
                0..=3 => 5,
                4 => 7,
                5 => 6,
                6 => 0,
                7 => {
                    if random() % 2 == 0 {
                        5
                    } else {
                        0
                    }
                }
                _ => match random() % 16 {
                    0..=3 => 0,
                    4..=6 => 1,
                    7 => 2,
                    8 => 3,
                    9..=13 => 5,
                    _ => 6,
                },
            })
            .collect()
    };
    let mut bots: Vec<_> = styles
        .iter()
        .map(|&style| models[style as usize].spawn(random()))
        .collect();
    let mut g = start(n, seed);
    let mut actions = Vec::new();
    while g.phase != Phase::Finished {
        let seat = g.turn;
        for (i, a) in bots.iter_mut().enumerate() {
            a.observe(&g.observe(Some(i)));
        }
        let o = g.observe(Some(seat));
        let mut action = bots[seat].act(&o);
        if (if second {
            styles[seat] == 11
        } else {
            mode == 5
        }) && g.phase == Phase::Playing
            && random() % 10 == 0
        {
            if random() % 2 == 0 && o.legal_actions.contains(&Action::Stop) {
                action = Action::Stop;
            } else {
                action = o.legal_actions[random() as usize % o.legal_actions.len()].clone();
            }
        }
        actions.push(action_id(&action) as u8);
        g.step(seat, action).unwrap();
        assert!(actions.len() < 20000);
    }
    Record {
        seed,
        styles,
        actions,
    }
}

fn main() {
    let names = [
        "r3",
        "planner-v3",
        "planner-v1",
        "tactician-v1",
        "apprentice-v1",
        "read-mid",
        "read-mix",
        "read-strong",
        "turn:mid:5:25:1200:100",
        "turn:strong:5:25:1200:100",
        "turn:mid",
        "turn:mid:5:25:1200:100",
        "blend-25",
        "blend-60",
        "memory-100",
        "memory-25",
    ];
    let args: Vec<_> = std::env::args().collect();
    let seed: u64 = args[2].parse().unwrap();
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let second = args.get(5).is_some_and(|s| s == "search");
    assert!(games >= workers && workers > 0);
    let mut out = BufWriter::new(File::create_new(&args[1]).unwrap());
    let models: Vec<Vec<Entry>> = (2..=5)
        .map(|n| names.iter().map(|s| Entry::new(s, n)).collect())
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
                            let n = 2 + k % 4;
                            generate(seed + k as u64, &models[n - 2], n, second)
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

//! Policy iteration. Capture only actor-observable features at the turn boundary.
//! JSONL replay and round labels are offline outputs, never inference inputs.
//! Only --handoffs emits the optional arrays used by the value trainer.
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
#[path = "round4/sample.rs"]
mod sample;
use entrant::Entry;
use magician_ai::{
    insight::{
        equity::{Position, Table},
        value::{Context, Marginals},
    },
    policy::action_id,
};
use magician_engine::{Action, Phase};
use round4::{Record, start};
use sample::Sample;
use std::{
    fs::File,
    io::{BufWriter, Write},
    time::Instant,
};

#[derive(Clone, Copy)]
struct League {
    four: bool,
    population: bool,
    adaptive: bool,
    handoffs: bool,
    signals: bool,
}

fn generate(
    n: usize,
    seed: u64,
    entries: &[Entry],
    league: League,
    table: &Table,
    out: &mut Vec<u8>,
) -> Record {
    let League {
        four,
        population,
        adaptive,
        handoffs,
        signals,
    } = league;
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x6cb1_8faa_7331_2311;
    let mut rand = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mode = rand() % 10;
    let players: Vec<_> = (0..n)
        .map(|_| match mode {
            0..=3 => 0,
            4 => 1,
            5 | 6 => 2 + rand() as usize % 4,
            7 => rand() as usize % 4,
            8 => {
                if rand() % 2 == 0 {
                    0
                } else {
                    6
                }
            }
            _ => {
                if rand() % 2 == 0 {
                    1
                } else {
                    7 + rand() as usize % 3
                }
            }
        })
        .collect();
    let styles: Vec<_> = players
        .iter()
        .map(|&i| [16, 17, 18, 19, 20, 21, 0, 8, 5, 1][i])
        .collect();
    let styles = if four {
        players
            .iter()
            .map(|&i| [16, 17, 18, 19, 20, 21, 0, 8, 7, 3][i])
            .collect::<Vec<_>>()
    } else {
        styles
    };
    // In mixed-skill games every advanced player logs their own *estimated*
    // opponent styles, as of each handoff. Actual style IDs are offline
    // metadata used to stratify outcomes, never included as input features.
    let (players, styles) = if population {
        let mode = rand() % 20;
        let count = if adaptive {
            // Include entire tables of recent policies to avoid optimizing
            // only the response to previous generations.
            match mode {
                0..=3 => 1,
                4..=7 => 2,
                8..=10 => 3,
                _ => 4,
            }
        } else {
            match mode {
                0..=5 => 1,
                6..=12 => 2,
                13..=16 => 3,
                _ => 4,
            }
        };
        let mut players: Vec<_> = (0..4)
            .map(|i| {
                if i < count {
                    if adaptive {
                        match rand() % 16 {
                            0..=4 => 0,
                            5..=8 => 1,
                            9..=10 => 2,
                            11..=12 => 3,
                            13 => 4,
                            _ => 5,
                        }
                    } else {
                        match rand() % 12 {
                            0..=5 => 0,
                            6..=7 => 1,
                            8 => 2,
                            9 => 3,
                            10 => 4,
                            _ => 5,
                        }
                    }
                } else if matches!(mode,0..=2|6..=9|13|14) {
                    6
                } else {
                    match rand() % 16 {
                        0..=3 => 6,
                        4..=5 => 7,
                        6 => 8,
                        7 => 9,
                        8 => 10,
                        9 => 11,
                        10 => 12,
                        11 => 13,
                        12 => 14,
                        13 => 15,
                        14 => 16,
                        _ => 17,
                    }
                }
            })
            .collect();
        for i in (1..4).rev() {
            players.swap(i, rand() as usize % (i + 1));
        }
        let mut labels: Vec<u8> = players
            .iter()
            .map(|&i| {
                [
                    16, 17, 18, 19, 20, 21, 0, 1, 2, 3, 4, 5, 7, 8, 9, 12, 13, 14,
                ][i]
            })
            .collect();
        if signals {
            for (&which, label) in players.iter().zip(&mut labels) {
                *label = match which {
                    0..=2 => 24, // considers all three listeners
                    3 | 4 => 25, // considers only the next seat
                    5 => 23,     // recent conventional policy
                    _ => *label,
                };
            }
        }
        (players, labels)
    } else {
        (players, styles)
    };
    let mut bots: Vec<_> = players.iter().map(|&i| entries[i].spawn(rand())).collect();
    let mut pending: Vec<(Sample, [u8; 24])> = vec![];
    let mut g = start(n, seed);
    let mut actions = vec![];
    while g.phase != Phase::Finished {
        for (i, bot) in bots.iter_mut().enumerate() {
            let o = g.observe(Some(i));
            bot.observe(&o);
            if handoffs
                && o.phase == Phase::Playing
                && styles[i] >= 16
                && o.last_transition.as_ref().is_some_and(|t| {
                    t.player == i && (t.success == Some(false) || t.action == Action::Stop)
                })
            {
                let b = bot.agent.belief.as_ref().unwrap();
                let context = Context::new(&o, &bot.observer.history, table);
                let position = Position::new(&o);
                let features = context
                    .encode(position, b.unseen, Marginals::new(b), table)
                    .map(|v| (v * 255.).round() as u8);
                let readings = if population {
                    magician_ai::insight::population::Readings::from_memory(b, &bot.observer).0
                } else {
                    [0; 24]
                };
                pending.push((
                    Sample {
                        seat: i,
                        position,
                        features,
                    },
                    readings,
                ));
            }
        }
        let actor = g.turn;
        let o = g.observe(Some(actor));
        let mut a = bots[actor].act(&o);
        if (!population || adaptive) && mode == 7 && g.phase == Phase::Playing && rand() % 8 == 0 {
            if rand() % 2 == 0 && o.legal_actions.contains(&Action::Stop) {
                a = Action::Stop;
            } else {
                a = o.legal_actions[rand() as usize % o.legal_actions.len()].clone();
            }
        }
        actions.push(action_id(&a) as u8);
        g.step(actor, a).unwrap();
        if g.result.is_some() {
            for (row, readings) in pending.drain(..) {
                let style = styles[row.seat];
                row.label(&g, table, style, out);
                if population {
                    out.extend(readings);
                }
            }
        }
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
    assert!(games >= workers && workers > 0);
    let next = args.get(5).is_some_and(|arg| arg == "specialist");
    let advanced = args.get(5).is_some_and(|arg| arg == "advanced");
    let general = advanced || args.get(5).is_some_and(|arg| arg == "generalist");
    let latest = args.get(5).is_some_and(|arg| arg == "vanguard");
    let preview = args.get(5).is_some_and(|arg| arg == "preview");
    let signals = preview || args.get(5).is_some_and(|arg| arg == "signals");
    let adaptive = latest || signals || args.get(5).is_some_and(|arg| arg == "adaptive");
    let population = adaptive || args.get(5).is_some_and(|arg| arg == "population");
    let four = next || population || args.get(5).is_some_and(|arg| arg == "four");
    let league = League {
        four,
        population,
        adaptive,
        handoffs: args.iter().any(|a| a == "--handoffs"),
        signals,
    };
    let names: &[&str] = if preview {
        // The first three slots jointly receive 11/16 of advanced seats.
        // Use the exact shipped policy, including its dynamic concealment.
        // Only public actions and seed-based replay metadata are needed.
        assert!(!league.handoffs);
        &[
            "expectimax-v4",
            "expectimax-v4",
            "expectimax-v4",
            "neighbor-165:owl:signal:feint:hold:adjust-100:field-68:reach:candidate:v2:guard-aware:5:10:120:25",
            "conceal-110:signal:feint:hold:adjust-100:field-68:reach:v2:guard-aware",
            "owl:signal:feint:hold:adjust-100:field-68:reach:candidate:v2:guard-aware:5:10:120:25",
            "r3",
            "planner-v3",
            "planner-v1",
            "tactician-v1",
            "apprentice-v2",
            "read-mid",
            "read-strong",
            "turn:mid:5:25:1200:100",
            "turn:strong:5:25:1200:100",
            "memory-75",
            "blend-5.9",
            "planning-63",
        ]
    } else if signals {
        &[
            "veil-120:signal:feint:hold:adjust-100:field-68:reach:candidate:v2:guard-aware",
            "veil-65:hold:adjust-100:field-68:reach:candidate:v2:guard-aware",
            "veil-200:hold:adjust-100:field-68:reach:candidate:v2:guard-aware",
            "conceal-110:signal:feint:hold:adjust-100:field-68:reach:candidate:v2:guard-aware",
            "conceal-195:hold:adjust-100:field-68:reach:candidate:v2:guard-aware",
            "signal:feint:hold:adjust-100:field-68:reach:candidate:v2:guard-aware",
            "r3",
            "planner-v3",
            "planner-v1",
            "tactician-v1",
            "apprentice-v2",
            "read-mid",
            "read-strong",
            "turn:mid:5:25:1200:100",
            "turn:strong:5:25:1200:100",
            "memory-75",
            "blend-33",
            "planning-63",
        ]
    } else if latest {
        &[
            "signal:feint:adjust-100:field-68:reach:candidate:v2:guard-light:5:25:300:70",
            "adjust-100:field-68:reach:v2:guard:5:25:300:70",
            "adjust-80:reach:candidate:v2:tight:5:25:500:70",
            "route--68:reach:v2:mix:5:25:500:70",
            "vary-10:signal:feint:adjust-100:field-68:reach:v2:guard:5:25:500:80",
            "vary-14:adjust-80:field-95:reach:candidate:v2:robust:5:25:500:80",
            "r3",
            "planner-v3",
            "planner-v1",
            "tactician-v1",
            "apprentice-v2",
            "read-mid",
            "read-strong",
            "turn:mid:5:25:1200:100",
            "turn:strong:5:25:1200:100",
            "memory-75",
            "blend-33",
            "planning-63",
        ]
    } else if adaptive {
        &[
            "reach:candidate:v2:guard:5:25:500:70",
            "route--68:reach:v2:guard:5:25:500:70",
            "aware:candidate:v2:mix:5:25:1200:80",
            "reach:v2:tight:5:25:1200:80",
            "vary-14:reach:candidate:v2:mix:5:25:1200:80",
            "vary-10:route--60:aware:v2:robust:5:25:500:80",
            "r3",
            "planner-v3",
            "planner-v1",
            "tactician-v1",
            "apprentice-v2",
            "read-mid",
            "read-strong",
            "turn:mid:5:25:1200:100",
            "turn:strong:5:25:1200:100",
            "memory-75",
            "blend-33",
            "planning-63",
        ]
    } else if population {
        &[
            "aware:v2:guard:5:25:1200:80",
            "four-c:v2:mix:5:25:1200:80",
            "wide:v2:strong:5:25:1200:80",
            "aware:v2:tight:5:25:1200:80",
            "vary-14:aware:v2:mix:5:25:1200:80",
            "vary-14:four-c:v2:robust:5:25:1200:80",
            "r3",
            "planner-v3",
            "planner-v1",
            "tactician-v1",
            "apprentice-v2",
            "read-mid",
            "read-strong",
            "turn:mid:5:25:1200:100",
            "turn:strong:5:25:1200:100",
            "memory-75",
            "blend-33",
            "planning-63",
        ]
    } else if advanced {
        &[
            "multi:candidate:v2:mix:5:25:500:70",
            "stakes:multi-old:candidate:v2:mix:5:25:500:70",
            "multi:candidate:v2:strong:5:25:1200:80",
            "multi:candidate:v2:tight:5:25:1200:80",
            "stakes:multi-old:v2:mix:5:25:1200:80",
            "vary-14:multi:candidate:v2:robust:5:25:500:80",
            "r3",
            "turn:mid:5:25:1200:100",
            "read-mid",
            "planner-v3",
        ]
    } else if general {
        &[
            "multi:candidate:v2:mix:5:25:1200:80",
            "wide:candidate:v2:mix:5:25:1200:80",
            "multi:candidate:v2:strong:5:25:1200:80",
            "wide:candidate:v2:tight:5:25:1200:80",
            "new:v2:mix:5:25:1200:80",
            "vary-16:multi:candidate:v2:robust:5:25:1200:80",
            "r3",
            "turn:mid:5:25:1200:100",
            "read-mid",
            "planner-v3",
        ]
    } else if next {
        &[
            "four-b:candidate:v2:guard:5:25:1200:80",
            "four-c:candidate:v2:mix:5:25:1200:80",
            "four-b:candidate:v2:strong:5:25:1200:80",
            "four-c:candidate:v2:tight:5:25:1200:80",
            "four-b:v2:mix:5:25:1200:80",
            "vary-16:four-c:candidate:v2:robust:5:25:1200:80",
            "r3",
            "turn:mid:5:25:1200:100",
            "read-strong",
            "tactician-v1",
        ]
    } else if four {
        &[
            "candidate:new:v2:mix:5:25:1200:80",
            "new:v2:mix:5:25:1200:80",
            "candidate:new:v2:tight:5:25:1200:80",
            "candidate:new:v2:cautious:5:25:1200:80",
            "new:v2:robust:5:25:1200:80",
            "v2:mix:5:25:1200:80",
            "r3",
            "turn:mid:5:25:1200:100",
            "read-strong",
            "tactician-v1",
        ]
    } else {
        &[
            "v2:mix:5:25:1200:100",
            "new:v2:mix:5:25:1200:100",
            "new:v2:tight:5:25:1200:100",
            "v2:strong:5:25:1200:100",
            "new:v2:robust:5:25:1200:100",
            "v2:basic:5:25:1200:100",
            "r3",
            "turn:mid:5:25:1200:100",
            "read-mid",
            "planner-v3",
        ]
    };
    let models: Vec<Vec<Entry>> = (2..=5)
        .map(|n| {
            if four && n != 4 {
                vec![]
            } else {
                names.iter().map(|s| Entry::new(s, n)).collect()
            }
        })
        .collect();
    let equity = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let mut reps = BufWriter::new(File::create_new(format!("{}.jsonl", args[1])).unwrap());
    let mut values = league.handoffs.then(|| {
        BufWriter::with_capacity(
            256 * 1024,
            File::create_new(format!("{}.bin", args[1])).unwrap(),
        )
    });
    let mut next = 0;
    let mut rows = 0;
    let mut moves = 0;
    let time = Instant::now();
    while next < games {
        let end = (next + workers * 100).min(games);
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for j in 0..workers {
                let a = next + (end - next) * j / workers;
                let b = next + (end - next) * (j + 1) / workers;
                let models = &models;
                let equity = &equity;
                jobs.push(scope.spawn(move || {
                    let mut states = vec![];
                    let mut games = vec![];
                    for k in a..b {
                        let n = if four {
                            4
                        } else if general {
                            [2, 3, 5][k % 3]
                        } else {
                            2 + k % 4
                        };
                        games.push(generate(
                            n,
                            seed + k as u64,
                            &models[n - 2],
                            league,
                            equity,
                            &mut states,
                        ));
                    }
                    (states, games)
                }));
            }
            for job in jobs {
                let (states, games) = job.join().unwrap();
                if let Some(writer) = &mut values {
                    writer.write_all(&states).unwrap();
                }
                rows += states.len() / if population { 280 } else { 256 };
                for r in games {
                    moves += r.actions.len();
                    serde_json::to_writer(&mut reps, &r).unwrap();
                    writeln!(reps).unwrap();
                }
            }
        });
        next = end;
        eprintln!(
            "{next}/{games} games, {moves} actions, {rows} handoffs in {:.2}s",
            time.elapsed().as_secs_f64()
        );
    }
    if let Some(mut values) = values {
        values.flush().unwrap();
    }
    reps.flush().unwrap();
}

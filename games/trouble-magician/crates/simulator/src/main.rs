//! Snapshot/restore are trusted offline research operations, never web APIs.
use magician_engine::{Action, Game, Phase};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Reset {
        players: usize,
        seed: u64,
        #[serde(default)]
        first: usize,
    },
    Observe {
        seat: Option<usize>,
    },
    Legal {
        seat: usize,
    },
    Step {
        seat: usize,
        action: Action,
    },
    Snapshot,
    Restore {
        state: Box<Game>,
    },
}
fn run(game: &mut Option<Game>, cmd: Command) -> Result<Value, String> {
    if let Command::Reset {
        players,
        seed,
        first,
    } = cmd
    {
        let mut g = Game::new(players, seed, first)?;
        g.record_events = false;
        g.events.clear();
        *game = Some(g);
        return Ok(json!({"ok":true}));
    }
    if let Command::Restore { state } = cmd {
        *game = Some(*state);
        return Ok(json!({"ok":true}));
    }
    let g = game.as_mut().ok_or("请先 reset 或 restore")?;
    match cmd {
        Command::Observe { seat } => Ok(json!(g.observe(seat))),
        Command::Legal { seat } => Ok(json!(g.legal_actions(seat))),
        Command::Step { seat, action } => {
            g.step(seat, action)?;
            Ok(json!({"ok":true,"phase":g.phase,"turn":g.turn,"round":g.round,"winners":g.winners}))
        }
        Command::Snapshot => Ok(json!(g)),
        _ => unreachable!(),
    }
}
fn benchmark(count: usize) {
    let start = std::time::Instant::now();
    let mut steps = 0u64;
    let mut checksum = 0u64;
    for seed in 0..count {
        let mut g = Game::new(5, seed as u64, 0).unwrap();
        g.record_events = false;
        g.events.clear();
        let mut k = 0;
        // Fixed stress script, NOT an AI: rotate spell IDs, first secret, stop after one success.
        while g.phase != Phase::Finished {
            let action = match g.phase {
                Phase::RoundEnd => Action::NextRound,
                Phase::ChooseSecret => Action::TakeSecret {
                    index: g.secret_pool.iter().position(Option::is_some).unwrap(),
                },
                _ if g.cast_count > 0 => Action::Stop,
                _ => Action::Cast {
                    spell: (k % 8 + 1) as u8,
                },
            };
            k += 1;
            g.step(g.turn, action).unwrap();
            steps += 1;
        }
        checksum += g.players.iter().map(|p| p.score as u64).sum::<u64>();
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "{}",
        json!({"games":count,"steps":steps,"seconds":elapsed,"games_per_second":count as f64/elapsed,"steps_per_second":steps as f64/elapsed,"checksum":checksum,"driver":"fixed stress script; no AI"})
    );
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("bench") {
        benchmark(args.get(2).and_then(|x| x.parse().ok()).unwrap_or(10000));
        return;
    }
    let mut game = None;
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in io::stdin().lock().lines() {
        let result = line
            .map_err(|e| e.to_string())
            .and_then(|l| serde_json::from_str::<Command>(&l).map_err(|e| e.to_string()))
            .and_then(|cmd| run(&mut game, cmd));
        let response = match result {
            Ok(v) => v,
            Err(e) => json!({"error":e}),
        };
        if writeln!(out, "{response}")
            .and_then(|_| out.flush())
            .is_err()
        {
            break;
        }
    }
}

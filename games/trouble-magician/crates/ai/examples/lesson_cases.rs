//! Produce small, reproducible examples for testing the coach's writing.
//! cargo run --release -p magician-ai --example lesson_cases -- [count] [start]
//! To export only certain positions with their public history, append a
//! comma-separated list of game/sequence pairs, e.g. 6/82,7/47.
//! Pass --edges instead of a count for rare, paired teaching regressions.
//! The output contains only one participant's observation per position.
//! No matches, data files, network calls or fitting are needed by the UI.
use magician_ai::{
    Agent,
    features::action,
    insight::{equity::Table, signal::threatened},
    lesson::Notebook,
};
use magician_engine::{Game, Observation, Phase};
use serde_json::json;
use std::{io::Write, time::Instant};

fn checked(
    ix: usize,
    mut o: Observation,
    coach: &mut Agent,
    clues: &mut Notebook,
) -> serde_json::Value {
    o.events
        .retain(|event| event.round == o.round && event.kind != "round_start");
    let t = Instant::now();
    let note = coach.lesson_with_notes(&o, clues).unwrap();
    let micros = t.elapsed().as_micros();
    if o.phase == Phase::Playing {
        let d = coach.clone().decide(&o).unwrap();
        assert_eq!(note.action.as_ref(), Some(&d.action));
        assert_eq!(note.probabilities, d.probabilities);
        assert_eq!(note.estimates.len(), d.estimates.len());
        for e in &note.estimates {
            let original = d.estimates.iter().find(|v| v.action == e.action).unwrap();
            assert_eq!(e.value, original.value);
            assert_eq!(e.visits, original.visits);
        }
    }
    json!({"example":ix,"game":o,"lesson":note,"micros":micros})
}

// Synthetic prefixes end *before* a potential deliberate miss. Both
// present an immediate threat. Only one justifies a change of plan.
// No hidden state, seeds or future actions are in the emitted records.
fn edges() -> Vec<serde_json::Value> {
    let table = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let cases: &[(u64, usize, &[u8], u8)] = &[
        (
            1790100497,
            2,
            &[
                2, 6, 4, 4, 12, 8, 8, 8, 8, 7, 5, 2, 5, 1, 4, 10, 4, 7, 7, 6, 13, 6, 4, 4, 12, 5,
                6, 7, 4, 9, 8, 0, 2, 8,
            ],
            1,
        ),
        (
            1790101027,
            3,
            &[
                8, 4, 10, 6, 2, 5, 4, 12, 4, 11, 5, 6, 7, 13, 4, 10, 5, 6, 3, 4, 11, 4, 8, 0, 2, 6,
            ],
            5,
        ),
    ];
    cases
        .iter()
        .enumerate()
        .map(|(i, &(seed, seat, steps, expected))| {
            let mut g = Game::new(4, seed, 0).unwrap();
            let mut coach = Agent::for_players("expert", 4, 0);
            let mut notes = Notebook::default();
            for &k in steps {
                coach
                    .observe_lesson(&g.observe(Some(seat)), &mut notes)
                    .unwrap();
                g.step(g.turn, action(k as usize).unwrap()).unwrap();
            }
            let o = g.observe(Some(seat));
            assert_eq!(o.turn, seat);
            assert!(threatened(&o, &table));
            let row = checked(100_000 + i, o, &mut coach, &mut notes);
            let l = &row["lesson"];
            assert_eq!(l["action"]["spell"], expected);
            assert_eq!(l["probabilities"][1], 0.);
            assert_eq!(l["reason"] == "feint", expected == 1);
            let a = &l["analysis"];
            if expected == 1 {
                assert!(a["signals"].is_null() && a["discretion"].is_null());
                assert_eq!(
                    a["misdirection"]["winning_rolls"],
                    json!([[3], [3], [2, 3]])
                );
            } else {
                assert!(a["misdirection"].is_null());
            }
            row
        })
        .collect()
}

#[test]
fn the_same_visible_threat_does_not_always_justify_a_feint() {
    edges();
}

fn main() {
    let mut args = std::env::args().skip(1);
    let option = args.next();
    if option.as_deref() == Some("--edges") {
        for row in edges() {
            println!("{row}");
        }
        return;
    }
    let count = option.map_or(6, |a| a.parse::<usize>().unwrap());
    let start = args.next().map_or(0, |a| a.parse::<usize>().unwrap());
    let positions: Vec<(usize, u64)> = args
        .next()
        .iter()
        .flat_map(|s| s.split(','))
        .map(|key| {
            let (ix, sequence) = key.split_once('/').expect("game/sequence");
            (ix.parse().unwrap(), sequence.parse().unwrap())
        })
        .collect();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for ix in start..start + count {
        let last = positions
            .iter()
            .filter(|(i, _)| *i == ix)
            .map(|p| p.1)
            .max();
        if last.is_none() && !positions.is_empty() {
            continue;
        }
        let n = [4, 2, 4, 3, 4, 5][ix % 6];
        let seed = 17801 + ix as u64;
        let mut g = Game::new(n, seed, 0).unwrap();
        g.events.clear();
        g.record_events = !positions.is_empty();
        let mut seats: Vec<_> = (0..n)
            .map(|i| {
                let coach = Agent::for_players("expert", n, seed + i as u64);
                let opponent = if ix.is_multiple_of(2) && !(ix / 2).is_multiple_of(3) {
                    "expert"
                } else {
                    ["easy", "normal", "hard", "expert"][(i + ix) % 4]
                };
                (
                    coach,
                    Agent::for_players(opponent, n, seed + i as u64),
                    magician_ai::lesson::Notebook::default(),
                )
            })
            .collect();
        while g.phase != Phase::Finished {
            for (i, (coach, actor, clues)) in seats.iter_mut().enumerate() {
                let o = g.observe(Some(i));
                coach.observe_lesson(&o, clues).unwrap();
                actor.observe(&o).unwrap();
            }
            let o = g.observe(Some(g.turn));
            let (coach, actor, clues) = &mut seats[g.turn];
            if matches!(g.phase, Phase::Playing | Phase::ChooseSecret)
                && (positions.is_empty() || positions.contains(&(ix, o.sequence)))
            {
                writeln!(out, "{}", checked(ix, o.clone(), coach, clues)).unwrap();
            }
            if last == Some(g.sequence) {
                break;
            }
            let action = actor.decide(&o).unwrap().action;
            g.step(g.turn, action).unwrap();
        }
    }
}

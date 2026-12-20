//! Synthetic, paired forecast audit. Never linked into the game. Each
//! predictor sees one seat's masked observation; the referee scores the
//! guesses afterwards in memory. Print aggregates only, with no trace
//! files, saved seats, external models or training.
use crate::{
    Agent,
    belief::Belief,
    insight::{adjusted, physical::EvidenceWeights},
};
use magician_engine::{Action, Game, Phase};
use std::collections::BTreeMap;

#[derive(Default)]
struct Batch {
    count: usize,
    present: usize,
    predicted: [f64; 4],
    loss: [f64; 4],
}

impl Batch {
    fn add(&mut self, truth: bool, probs: [f64; 4]) {
        self.count += 1;
        self.present += usize::from(truth);
        for (j, p) in probs.into_iter().enumerate() {
            assert!((-1e-7..=1.0000001).contains(&p));
            self.predicted[j] += p;
            self.loss[j] += (p - f64::from(truth)).powi(2);
        }
    }
}

type Batches = BTreeMap<&'static str, Batch>;

fn forecast(seed: u64, mixed: bool) -> Batches {
    let mut game = Game::new(4, seed, (seed as usize / 4) % 4).unwrap();
    game.record_events = false;
    game.events.clear();
    let make = |name, i| Agent::for_players(name, 4, seed + i as u64);
    let mut coach: [_; 4] = std::array::from_fn(|i| make("expert", i));
    let mut guest: [_; 4] = std::array::from_fn(|i| {
        let level = ["easy", "normal", "hard", "expert"][(i + seed as usize) % 4];
        (mixed && level != "expert").then(|| make(level, i))
    });
    let mut incoming: Option<(usize, Belief)> = None;
    let mut audit = Batches::new();
    while game.phase != Phase::Finished {
        for i in 0..4 {
            let o = game.observe(Some(i));
            coach[i].observe(&o).unwrap();
            if let Some(player) = &mut guest[i] {
                player.observe(&o).unwrap();
            }
        }
        let seat = game.turn;
        let o = game.observe(Some(seat));
        let observer = &mut coach[seat];
        let mut current = None;
        if o.phase == Phase::Playing {
            let raw = observer.belief.as_ref().unwrap();
            let m = observer.insight.as_deref().unwrap();
            let fresh = adjusted(&o, raw, m).unwrap();
            if let Some((s, earlier)) = incoming.take() {
                assert_eq!(earlier.seat, seat);
                assert_eq!(earlier.sequence, game.sequence);
                let physical = EvidenceWeights::new(&m.history.seats[seat])
                    .at(raw.unseen)
                    .prob;
                let probs = [
                    physical[s],
                    raw.probabilities()[s],
                    earlier.probabilities()[s],
                    fresh.probabilities()[s],
                ];
                let shift = probs[3] - probs[2];
                // No selection on what the player eventually chooses or
                // whether another cast of this spell actually succeeds.
                let truth = game.players[seat].hand[s] > 0;
                let mut save = |group| audit.entry(group).or_default().add(truth, probs);
                save("all");
                if probs[0] > 1e-7 && probs[0] < 1. - 1e-7 {
                    save("uncertain");
                }
                if shift.abs() > 1e-6 {
                    save("reweighted");
                }
                if shift >= 0.10 {
                    save("rise10");
                }
                if shift <= -0.10 {
                    save("drop10");
                }
                if shift >= 0.20 {
                    save("rise20");
                }
                if shift <= -0.20 {
                    save("drop20");
                }
                if s == 7 && shift >= 0.15 {
                    save("fire15");
                }
                if s == 4 {
                    save("owl");
                }
                if s >= 5 {
                    save("common");
                }
            }
            current = Some(fresh);
        }
        let actor = guest[seat].as_mut().unwrap_or(observer);
        let d = actor.decide(&o).unwrap();
        if !mixed && let Some(fresh) = &current {
            assert_eq!(d.probabilities, fresh.probabilities());
        }
        if let Action::Cast { spell } = d.action {
            incoming = Some((usize::from(spell), current.unwrap()));
        }
        game.step(seat, d.action).unwrap();
        if game.turn != seat || !matches!(game.phase, Phase::Playing | Phase::ChooseSecret) {
            incoming = None;
        } else if let Some((_, b)) = &mut incoming {
            let resets = b.resets;
            b.update_supported(&game.observe(Some(seat))).unwrap();
            assert_eq!(b.resets, resets);
        }
    }
    audit
}

fn report(rows: &[Batches], name: &str) {
    // Cluster by match. The paired loss difference and its denominator
    // are both random. Do not treat two spells in a turn as independent.
    for key in [
        "all",
        "uncertain",
        "reweighted",
        "rise10",
        "drop10",
        "rise20",
        "drop20",
        "fire15",
        "owl",
        "common",
    ] {
        let group: Vec<_> = rows.iter().filter_map(|r| r.get(key)).collect();
        if group.is_empty() {
            continue;
        }
        let total = group.iter().map(|r| r.count).sum::<usize>() as f64;
        let average = |f: &dyn Fn(&Batch) -> f64| group.iter().map(|r| f(r)).sum::<f64>() / total;
        let truth = average(&|r| r.present as f64);
        let mut p = [0.; 4];
        let mut loss = [0.; 4];
        for i in 0..4 {
            p[i] = average(&|r| r.predicted[i]);
            loss[i] = average(&|r| r.loss[i]);
        }
        let diff = loss[3] - loss[2];
        let denom = rows.len() as f64;
        let se = (group
            .iter()
            .map(|r| (r.loss[3] - r.loss[2] - diff * r.count as f64).powi(2))
            .sum::<f64>()
            * denom
            / (denom - 1.))
            .sqrt()
            / total;
        println!("{name} {key} {total} {truth:.6} {p:.6?} {loss:.6?} {diff:.6} {se:.6}");
    }
}

#[test]
#[ignore = "synthetic calibration report, opt in with --ignored"]
fn conditional_forecasts() {
    let games = std::env::var("MAGICIAN_AUDIT_GAMES")
        .ok()
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(32);
    assert!(games >= 2);
    let offset = std::env::var("MAGICIAN_AUDIT_OFFSET")
        .ok()
        .map(|s| s.parse::<u64>().unwrap())
        .unwrap_or(0);
    println!("matches per setting {games}; offset {offset}");
    println!(
        "table cohort n observed [physical raw prior current] [Brier] current-prior paired-SE"
    );
    for (mixed, label) in [(false, "blood"), (true, "mixed")] {
        let rows: Vec<_> = (0..games)
            .map(|i| forecast(719_000 + offset + i as u64, mixed))
            .collect();
        report(&rows, label);
    }
}

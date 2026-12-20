//! Extend the paired openings through an actual match. Keep all agents,
//! memories, observed histories and random streams alive between rounds.
use super::{Action, Agent, Game, Table, action_id, first_round, watch};
use magician_engine::Phase;
use serde_json::{Value, json};

pub(super) fn finish(g: Game, seed: u64, spell: u8, table: &Table, levels: [&str; 4]) -> Value {
    let (summary, mut g, mut seats) = first_round(g, seed, spell, false, table, levels);
    while g.phase != Phase::Finished {
        for (i, a) in seats.iter_mut().enumerate() {
            a.observe(&g.observe(Some(i))).unwrap();
        }
        let i = g.turn;
        let d = seats[i].decide(&g.observe(Some(i))).unwrap();
        g.step(i, d.action).unwrap();
        assert!(g.sequence < 4096);
    }
    assert!(!g.winners.is_empty());
    let share = f64::from(g.winners.contains(&0)) / g.winners.len() as f64;
    json!({"opening":summary,"rounds":g.round,"share":share})
}

// This is a separate fork and has no effect on the match. Right after a
// missed dream, compare the uncalibrated posterior for each listener with
// and without the first speech weight. Only the next player is making a
// decision now, so only for them can we also observe the calibrated odds.
pub(super) fn listeners(start: &Game, seed: u64, guesses: &[[f32; 2]]) -> Value {
    if start.players[0].hand[3] > 0 {
        return Value::Null;
    }
    let mut g = start.clone();
    g.step(0, Action::Cast { spell: 3 }).unwrap();
    assert_eq!(g.turn, 1);
    assert_eq!(guesses.len(), 3);
    let mut result = Vec::new();
    for (j, cue) in guesses.iter().enumerate() {
        let i = j + 1;
        let mut silent = Agent::for_players("expert", 4, seed ^ ((i as u64 + 1) * 881));
        watch(&mut silent, start, i, false);
        let mut heard = silent.clone();
        watch(&mut silent, &g, i, true);
        watch(&mut heard, &g, i, false);
        let raw = [&silent, &heard].map(|a| a.belief.as_ref().unwrap().probabilities()[3]);
        let mut record = json!({"holds":g.players[i].hand[3]>0,"expected":cue,"raw":raw});
        if i == 1 {
            let pair=[&mut silent,&mut heard].map(|a| {
                let decision=a.decide(&g.observe(Some(i))).unwrap();
                let spell=action_id(&decision.action);
                assert!((1..=8).contains(&spell));
                json!({"p":decision.probabilities[3],"dream":spell==3,"miss":g.players[i].hand[spell]==0})
            });
            record["decision"] = json!(pair);
        }
        result.push(record);
    }
    json!(result)
}

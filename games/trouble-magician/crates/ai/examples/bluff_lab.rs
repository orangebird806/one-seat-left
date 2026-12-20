//! Paired four-seat intervention experiment. The caller must be *certain*
//! a spell is absent and see that exact spell in the next player's hand.
//! A third diagnostic records the next player's immediate response to the
//! same damage if they ignore the soft evidence of this one declaration.
//! The diagnostics are labels only and never inputs to the active policy.
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::{Bot, Entry};
use magician_ai::{
    insight::equity::{Position, Table},
    policy::action_id,
};
use magician_engine::{Action, Game, Observation, Phase};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufWriter, Write},
    time::Instant,
};

fn result(g: &Game, table: &Table, actor: usize) -> Value {
    let row = g.result.as_ref().unwrap();
    let shares = if g.phase == Phase::Finished {
        let mut w = [0.; 5];
        for &winner in &g.winners {
            w[winner] = 1. / g.winners.len() as f32;
        }
        w
    } else {
        let pos = Position::new(&g.observe(Some(0)));
        table.start(4, pos.score, g.turn)
    };
    let b = (actor + 1) % 4;
    json!([
        shares[actor],
        shares[b],
        row.gains[actor],
        row.gains[b],
        g.players[actor].hp,
        row.winner == Some(b),
        g.winners.contains(&b)
    ])
}

fn diagnostic(bot: &mut Bot<'_>, o: &Observation, s: usize, neutral: bool) -> Value {
    bot.observe_control(o, neutral);
    let p = bot.agent.belief.as_ref().unwrap().probabilities()[s];
    let a = bot.act(o);
    json!([p, action_id(&a)])
}

fn trial(g: &Game, bots: &[Bot<'_>], s: usize, table: &Table) -> (Value, Value, Value, u8) {
    let mut child = g.clone();
    let mut players = bots.to_vec();
    let actor = g.turn;
    child.step(actor, Action::Cast { spell: s as u8 }).unwrap();
    assert_eq!(child.last_transition.as_ref().unwrap().success, Some(false));
    let hp = child.players[actor].hp;
    let mut neutral = Value::Null;
    let mut normal = Value::Null;
    if child.phase == Phase::Playing {
        let b = child.turn;
        let o = child.observe(Some(b));
        neutral = diagnostic(&mut players[b].clone(), &o, s, true);
        normal = diagnostic(&mut players[b].clone(), &o, s, false);
    }
    while child.result.is_none() {
        for (i, bot) in players.iter_mut().enumerate() {
            bot.observe(&child.observe(Some(i)));
        }
        let b = child.turn;
        let a = players[b].act(&child.observe(Some(b)));
        child.step(b, a).unwrap();
    }
    (neutral, normal, result(&child, table, actor), hp)
}

fn generate(seed: u64, entries: &[Entry], table: &Table, writer: &mut Vec<u8>) -> usize {
    let mut g = round4::start(4, seed);
    let mut players: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(s, e)| e.spawn(seed.wrapping_mul(17107377) ^ ((s + 1) as u64 * 29917)))
        .collect();
    let mut pending: Vec<Value> = vec![];
    let mut probes = 0;
    while g.phase != Phase::Finished {
        for (i, p) in players.iter_mut().enumerate() {
            p.observe(&g.observe(Some(i)));
        }
        let actor = g.turn;
        let o = g.observe(Some(actor));
        let a = players[actor].act(&o);
        if g.phase == Phase::Playing && g.cast_count == 0 && o.players[actor].hp > 1 {
            let p = Position::new(&o);
            let probabilities = players[actor]
                .agent
                .belief
                .as_ref()
                .unwrap()
                .probabilities();
            let next = o.players[(actor + 1) % 4].hand.as_ref().unwrap();
            for s in 1..=8 {
                if probabilities[s] != 0. || !next.contains(&(s as u8)) {
                    continue;
                }
                let cast = p.hit(1, s, if s == 1 { 3 } else { 1 });
                let lethal = cast.hand[1] == 0 || cast.hp[..4].contains(&0);
                if s != 1 && !lethal {
                    continue;
                }
                let (quiet, signal, forced, hp) = trial(&g, &players, s, table);
                let win = lethal && cast.finish(table, 1, true, cast.hand[1] == 0)[1] >= 0.99999;
                pending.push(json!({
                    "seed":seed,"round":g.round,"seq":o.sequence,"actor":actor,"spell":s,
                    "hp":p.hp,"scores":p.score,"stones":p.hand,"secret":p.secret,"deck":p.deck,
                    "legal_kill":lethal,"can_win":win,"forced_hp":hp,
                    "usual_action":action_id(&a),"top":probabilities.into_iter().fold(0.,f64::max),
                    "no_signal":quiet,"signal":signal,"forced":forced
                }));
            }
        }
        g.step(actor, a).unwrap();
        if g.result.is_some() {
            for mut row in pending.drain(..) {
                row["usual"] = result(&g, table, row["actor"].as_u64().unwrap() as usize);
                serde_json::to_writer(&mut *writer, &row).unwrap();
                writer.push(b'\n');
                probes += 1;
            }
        }
    }
    probes
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mut out = BufWriter::new(File::create_new(&args[1]).unwrap());
    let seed: u64 = args[2].parse().unwrap();
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let entries: Vec<_> = args[5].split(',').map(|s| Entry::new(s, 4)).collect();
    assert_eq!(entries.len(), 4);
    let table = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let start = Instant::now();
    let mut done = 0;
    let mut count = 0;
    while done < games {
        let end = games.min(done + workers * 35);
        std::thread::scope(|scope| {
            let mut tasks = vec![];
            for w in 0..workers {
                let a = done + (end - done) * w / workers;
                let b = done + (end - done) * (w + 1) / workers;
                let entries = &entries;
                let table = &table;
                tasks.push(scope.spawn(move || {
                    let mut bytes = vec![];
                    let mut n = 0;
                    for i in a..b {
                        n += generate(seed + i as u64, entries, table, &mut bytes);
                    }
                    (n, bytes)
                }));
            }
            for task in tasks {
                let (n, data) = task.join().unwrap();
                count += n;
                out.write_all(&data).unwrap();
            }
        });
        done = end;
        out.flush().unwrap();
        eprintln!(
            "{done}/{games}, {count} paired states, {:.1}s",
            start.elapsed().as_secs_f64()
        );
    }
}

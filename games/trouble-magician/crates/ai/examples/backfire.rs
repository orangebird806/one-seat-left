//! Known misses at one HP, or false non-dragon declarations against
//! a next player threatening to win. Both use offline paired continuations.
//! backfire HISTORY OUTPUT GAMES WORKERS POLICY [--divert]
#[path = "round4/branches.rs"]
mod branches;
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use branches::{play, restore};
use entrant::Entry;
use magician_ai::{
    features,
    insight::equity::{Position, Table},
    policy::action_id,
};
use magician_engine::Phase;
use round4::Record;
use serde_json::json;
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};

fn evaluate(policy: &Entry, r: &Record, out: &mut Vec<u8>) -> (usize, usize) {
    let mut cases = vec![];
    r.replay(|g, _, _| {
        if g.phase == Phase::Playing
            && g.players[g.turn].hp == 1
            && g.players
                .iter()
                .enumerate()
                .all(|(i, p)| i == g.turn || p.score + (p.secrets.len() as u32) < 7)
        {
            cases.push((g.turn, g.sequence));
        }
    });
    let mut opportunities = 0;
    let mut chosen = 0;
    for (a, seq) in cases {
        let (g, actor) = restore(r, seq, a, policy);
        let o = g.observe(Some(a));
        let adjusted = actor.decision_belief(&o);
        let b = adjusted
            .as_ref()
            .unwrap_or_else(|| actor.agent.belief.as_ref().unwrap());
        let Some((spell, payoff)) = actor.backfire(&o, b) else {
            continue;
        };
        opportunities += 1;
        let d = actor.plan(&o, b, policy.search.unwrap());
        let delta = payoff - d.values[d.choice];
        if delta <= 0. {
            continue;
        }
        chosen += 1;
        let players = (0..4)
            .map(|i| {
                if i == a {
                    actor.clone()
                } else {
                    restore(r, seq, i, policy).1
                }
            })
            .collect::<Vec<_>>();
        let first = |id| play(&g, &players, features::action(id).unwrap(), false, spell);
        let normal = first(d.choice);
        let sacrifice = first(spell);
        assert_eq!(sacrifice["damage"], 1);
        assert_eq!(sacrifice["round"]["gains"][a], 0);
        assert_eq!(sacrifice["round"]["steps"], 1);
        assert_eq!(sacrifice["terminal"], false);
        let row = json!({"seed":r.seed,"seq":seq,"actor":a,"history":&r.actions[..seq as usize],
            "hp":o.players.iter().map(|p|p.hp).collect::<Vec<_>>(),
            "scores":o.players.iter().map(|p|p.score).collect::<Vec<_>>(),
            "secrets":o.players.iter().map(|p|p.secret_count).collect::<Vec<_>>(),
            "cards":o.players.iter().map(|p|p.hand_count).collect::<Vec<_>>(),
            "ordinary_value":d.values[d.choice],"backfire_value":payoff,"gain":delta,
            "ordinary":normal,"backfire":sacrifice});
        serde_json::to_writer(&mut *out, &row).unwrap();
        out.push(b'\n');
    }
    (opportunities, chosen)
}

/// Find a sole winning declaration, even allowing the dragon its best roll.
/// Only observable hands and public resources enter this test.
fn threat(p: Position, hand: &[u8], table: &Table) -> Option<usize> {
    let mut sole = None;
    for &s in hand {
        let spell = usize::from(s);
        if sole == Some(spell) {
            continue;
        }
        let q = p.hit(1, spell, 3);
        let clear = q.hand[1] == 0;
        if q.score[1] + q.secret[1] >= 5
            && (clear || q.hp[..4].contains(&0))
            && q.finish(table, 1, true, clear)[1] > 0.5
        {
            if spell == 1 || sole.is_some() {
                return None;
            }
            sole = Some(spell);
        }
    }
    sole
}

fn divert(policy: &Entry, r: &Record, table: &Table, out: &mut Vec<u8>) -> (usize, usize) {
    let mut cases = vec![];
    r.replay(|g, _, _| {
        if g.phase != Phase::Playing || g.cast_count > 0 || g.players[g.turn].hp < 2 {
            return;
        }
        let o = g.observe(Some(g.turn));
        let hand = o.players[(g.turn + 1) % 4].hand.as_ref().unwrap();
        let mut p = Position::new(&o);
        if let Some(spell) = threat(p, hand, table) {
            p.hp[0] -= 1;
            if threat(p, hand, table) == Some(spell) {
                cases.push((g.turn, g.sequence, spell));
            }
        }
    });
    let mut paired = 0;
    for &(a, seq, spell) in &cases {
        let (game, mut actor) = restore(r, seq, a, policy);
        let o = game.observe(Some(a));
        let adjusted = actor.decision_belief(&o);
        let belief = adjusted
            .as_ref()
            .unwrap_or_else(|| actor.agent.belief.as_ref().unwrap());
        if belief.hypotheses.iter().any(|h| h.hand[spell] != 0) {
            continue;
        }
        let prediction = actor.plan(&o, belief, policy.search.unwrap());
        let usual = actor.act(&o);
        assert_eq!(action_id(&usual), prediction.choice);
        assert_ne!(prediction.choice, spell);
        let players = (0..4)
            .map(|i| {
                if i == a {
                    actor.clone()
                } else {
                    restore(r, seq, i, policy).1
                }
            })
            .collect::<Vec<_>>();
        let compare = |first, neutral| play(&game, &players, first, neutral, spell);
        let fake = features::action(spell).unwrap();
        let feint = compare(fake.clone(), false);
        let ignore = compare(fake, true);
        assert_eq!(feint["damage"], 1);
        assert_eq!(feint["damage"], ignore["damage"]);
        let row = json!({"seed":r.seed,"seq":seq,"actor":a,"spell":spell,
            "hp":o.players[a].hp,"hand":o.players[(a+1)%4].hand,
            "usual":prediction.choice,"estimate":prediction.values[prediction.choice],
            "ordinary":compare(usual, false),"feint":feint,"ignore":ignore});
        serde_json::to_writer(&mut *out, &row).unwrap();
        out.push(b'\n');
        paired += 1;
    }
    (cases.len(), paired)
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let policy = &Entry::new(&args[5], 4);
    let table = args
        .get(6)
        .filter(|s| s.as_str() == "--divert")
        .map(|_| Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap());
    let mut out = BufWriter::new(File::create_new(&args[2]).unwrap());
    let mut lines = BufReader::new(File::open(&args[1]).unwrap())
        .lines()
        .take(games);
    let (mut seen, mut count, mut selected) = (0, 0, 0);
    let start = Instant::now();
    loop {
        let parts = lines
            .by_ref()
            .take(64 * workers)
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        if parts.is_empty() {
            break;
        }
        seen += parts.len();
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for part in parts.chunks(64) {
                let table = &table;
                jobs.push(scope.spawn(move || {
                    let mut buf = vec![];
                    let (mut c, mut n) = (0, 0);
                    for line in part {
                        let r: Record = serde_json::from_str(line).unwrap();
                        assert_eq!(r.styles.len(), 4);
                        let (eligible, chosen) = if let Some(t) = table {
                            divert(policy, &r, t, &mut buf)
                        } else {
                            evaluate(policy, &r, &mut buf)
                        };
                        c += eligible;
                        n += chosen;
                    }
                    (c, n, buf)
                }));
            }
            for job in jobs {
                let (c, n, buf) = job.join().unwrap();
                count += c;
                selected += n;
                out.write_all(&buf).unwrap();
            }
        });
        eprintln!(
            "{seen}/{games}, {count} eligible, {selected} chosen, {:.2}s",
            start.elapsed().as_secs_f32()
        );
    }
    assert_eq!(seen, games);
    writeln!(
        out,
        "{}",
        json!({"matches":games,"eligible":count,
        "selected":selected,"policy":args[5]})
    )
    .unwrap();
    out.flush().unwrap();
}

//! Audit deliberate misses on reachable positions from a match recording.
//! Reconstruct each player's own observation history. The scorekeeper branches
//! from the same deal, including identical future engine RNG at the branch point.
//! signal_replay INPUT OUTPUT GAMES WORKERS CALLER TARGET [OTHER]
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::{Bot, Entry};
use magician_ai::{
    insight::{
        equity::{Position, Table},
        signal,
    },
    policy::action_id,
};
use magician_engine::{Action, Game, Phase};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};

fn outcome(start: &Game, bots: &[Bot<'_>], first: Action, neutral: bool, table: &Table) -> Value {
    let mut g = start.clone();
    let mut bots = bots.to_vec();
    let a = g.turn;
    let b = (a + 1) % 4;
    g.step(a, first).unwrap();
    let mut guess = None;
    let mut response = None;
    let mut steps = 0;
    while g.result.is_none() {
        for (i, bot) in bots.iter_mut().enumerate() {
            bot.observe_control(&g.observe(Some(i)), neutral && steps == 0 && i == b);
        }
        let actor = g.turn;
        let action = bots[actor].act(&g.observe(Some(actor)));
        if actor == b && response.is_none() {
            guess = Some(bots[b].agent.belief.as_ref().unwrap().probabilities()[1]);
            response = Some(action_id(&action));
        }
        g.step(actor, action).unwrap();
        steps += 1;
        assert!(steps < 1000);
    }
    let terminal = g.phase == Phase::Finished;
    let shares = if terminal {
        let mut p = [0.; 5];
        for &i in &g.winners {
            p[i] = 1. / g.winners.len() as f32;
        }
        p
    } else {
        let p = Position::new(&g.observe(Some(0)));
        table.start(4, p.score, g.turn)
    };
    json!({"caller":shares[a],"target":shares[b],"guess":guess,"reply":response,
        "terminal":terminal,"gains":g.result.as_ref().unwrap().gains,"winner":g.winners,
        "hp":g.players.iter().map(|p|p.hp).collect::<Vec<_>>()})
}

fn audit(r: &round4::Record, e: &[Entry], table: &Table, buf: &mut Vec<u8>) -> usize {
    assert_eq!(r.styles.len(), 4);
    let mut candidates = vec![];
    r.replay(|g, _, _| {
        if g.phase == Phase::Playing
            && g.cast_count == 0
            && g.players[g.turn].hp > 3
            && signal::threatened(&g.observe(Some(g.turn)), table)
        {
            candidates.push((g.turn, g.sequence));
        }
    });
    for &(a, seq) in &candidates {
        let b = (a + 1) % 4;
        let initial = |i: usize| r.seed.wrapping_mul(17994403) ^ (33881 * (i as u64 + 1));
        let mut bots: Vec<_> = (0..4)
            .map(|i| e[(i + 4 - a) % 4].spawn(initial(i)))
            .collect();
        let mut g = round4::start(4, r.seed);
        for step in 0..=seq {
            for (i, x) in bots.iter_mut().enumerate() {
                x.observe(&g.observe(Some(i)));
            }
            if g.sequence == seq {
                break;
            }
            g.step(
                g.turn,
                magician_ai::features::action(r.actions[step as usize] as usize).unwrap(),
            )
            .unwrap();
        }
        assert_eq!(g.sequence, seq);
        assert_eq!(g.turn, a);
        let o = g.observe(Some(a));
        let mut plain = bots[a].clone();
        plain.cfg = &e[4];
        let normal = plain.act(&o);
        let mut test = bots[a].clone();
        let choice = test.act(&o);
        let dragon = Action::Cast { spell: 1 };
        assert_ne!(normal, dragon);
        assert!(choice == dragon || choice == normal);
        assert_eq!(
            bots[a].agent.belief.as_ref().unwrap().probabilities()[1],
            0.
        );
        let usual = outcome(&g, &bots, normal.clone(), false, table);
        let feint = outcome(&g, &bots, dragon.clone(), false, table);
        let neutral = outcome(&g, &bots, dragon.clone(), true, table);
        let row = json!({"seed":r.seed,"seq":seq,"round":o.round,"actor":a,"target":b,
            "hand":o.players[b].hand,"hp":o.players.iter().map(|p|p.hp).collect::<Vec<_>>(),
            "scores":o.players.iter().map(|p|p.score).collect::<Vec<_>>(),"deck":o.deck_count,
            "usual_action":action_id(&normal),"called":choice==dragon,"forecast":test.forecast,"ordinary":usual,
            "feint":feint,"ignore":neutral});
        serde_json::to_writer(&mut *buf, &row).unwrap();
        buf.push(b'\n');
    }
    candidates.len()
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let model = &args[5];
    let target = &args[6];
    let rest = args.get(7).unwrap_or(target);
    let entries: Vec<_> = [&format!("signal:{model}"), target, rest, rest, model]
        .into_iter()
        .map(|s| Entry::new(s, 4))
        .collect();
    assert!(entries[0].observer.is_some() && !entries[4].tells);
    assert_ne!(
        entries[1].version,
        magician_ai::Version::Expert4,
        "use the explicit observer configuration to control the first signal"
    );
    let table = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let mut out = BufWriter::new(File::create_new(&args[2]).unwrap());
    let mut input = BufReader::new(File::open(&args[1]).unwrap())
        .lines()
        .take(games);
    let begin = Instant::now();
    let mut seen = 0;
    let mut count = 0;
    loop {
        let lines: Vec<_> = input
            .by_ref()
            .take(80 * workers)
            .map(Result::unwrap)
            .collect();
        if lines.is_empty() {
            break;
        }
        std::thread::scope(|s| {
            let mut jobs = vec![];
            for chunk in lines.chunks(80) {
                let e = &entries;
                let t = &table;
                jobs.push(s.spawn(move || {
                    let mut buf = vec![];
                    let mut n = 0;
                    for line in chunk {
                        let r = serde_json::from_str(line).unwrap();
                        n += audit(&r, e, t, &mut buf);
                    }
                    (n, buf)
                }));
            }
            for j in jobs {
                let (n, buf) = j.join().unwrap();
                count += n;
                out.write_all(&buf).unwrap();
            }
        });
        seen += lines.len();
        out.flush().unwrap();
        eprintln!(
            "{seen}/{games}, {count} eligible, {:.2}s",
            begin.elapsed().as_secs_f64()
        );
    }
    assert_eq!(seen, games);
}

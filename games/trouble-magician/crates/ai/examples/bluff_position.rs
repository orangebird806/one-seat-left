//! Four-player counterfactual exercises. Enumerate the acting player's unknown
//! hand exactly. Integrate D3 outcomes and unobserved secret order by sampling.
//! A scenario describes only public counts, the three visible hands and the
//! actor's own private stones. It is a standalone test position with no log.
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::Entry;
use magician_ai::{
    belief::Belief,
    insight::equity::{Position, Table},
    policy::action_id,
};
use magician_engine::{Action, Game, Phase};
use serde::Deserialize;
use serde_json::json;
use std::io::BufRead;

#[derive(Deserialize)]
struct Case {
    id: String,
    hp: [u8; 4],
    score: [u32; 4],
    others: [Vec<u8>; 3],
    pool: Vec<u8>,
}

fn setup(case: &Case) -> Game {
    let mut g = round4::start(4, 7194);
    g.round = 5;
    g.deck.clear();
    g.board = std::array::from_fn(|s| s as u8);
    assert!((5..=9).contains(&case.pool.len()));
    for i in 0..4 {
        let p = &mut g.players[i];
        p.hp = case.hp[i];
        p.score = case.score[i];
        p.hand = [0; 9];
        assert!((1..=6).contains(&p.hp) && p.score < 8);
        let stones = if i == 0 {
            &case.pool[4..]
        } else {
            &case.others[i - 1][..]
        };
        assert!((1..=5).contains(&stones.len()));
        for &s in stones {
            p.hand[s as usize] += 1;
            g.board[s as usize] = g.board[s as usize].checked_sub(1).unwrap();
        }
    }
    for i in 0..4 {
        let s = case.pool[i];
        g.secret_pool[i] = Some(s);
        g.board[s as usize] = g.board[s as usize].checked_sub(1).unwrap();
    }
    assert_eq!(
        g.board[4], 0,
        "four unclaimed slots require all owls to be unplayed"
    );
    g
}

fn eval(case: &Case, entries: &[Entry], table: &Table, seed: u64, samples: usize, control: bool) {
    let g = setup(case);
    let b = Belief::new(&g.observe(Some(0))).unwrap();
    let mut initial = entries[0].spawn(731);
    let o = g.observe(Some(0));
    initial.observe(&o);
    let baseline = action_id(&initial.act(&o));
    let mut z = [[0.; 6]; 9];
    let mut actions = [[0.; 9]; 9];
    for h in &b.hypotheses {
        let mut pool = vec![];
        for s in 1..=8 {
            pool.extend(std::iter::repeat_n(
                s as u8,
                (b.unseen[s] - h.hand[s]) as usize,
            ));
        }
        assert_eq!(pool.len(), 4);
        let w = h.weight / samples as f64;
        for j in 0..samples {
            let mut start = g.clone();
            let mut r = (seed + j as u64).wrapping_mul(0x9e3779b97f4a7c15);
            start.players[0].hand = h.hand;
            for i in (1..4).rev() {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                pool.swap(i, (r as usize) % (i + 1));
            }
            for (slot, s) in start.secret_pool.iter_mut().zip(&pool) {
                *slot = Some(*s);
            }
            start.rng = r;
            let mut bots: Vec<_> = entries
                .iter()
                .enumerate()
                .map(|(i, e)| e.spawn(r ^ (19475 * i as u64)))
                .collect();
            for (i, bot) in bots.iter_mut().enumerate() {
                bot.observe(&start.observe(Some(i)));
            }
            for s in 1..=8 {
                let mut game = start.clone();
                let mut seats = bots.clone();
                game.step(0, Action::Cast { spell: s as u8 }).unwrap();
                let mut first = true;
                while game.result.is_none() {
                    let actor = game.turn;
                    for (i, bot) in seats.iter_mut().enumerate() {
                        bot.observe_control(
                            &game.observe(Some(i)),
                            control && game.sequence == 1 && s == 1 && i == 1,
                        );
                    }
                    let a = seats[actor].act(&game.observe(Some(actor)));
                    if actor == 1 && first {
                        let p = seats[1].agent.belief.as_ref().unwrap().probabilities()[1];
                        z[s][3] += w * p;
                        z[s][4] += w;
                        actions[s][action_id(&a)] += w;
                        first = false;
                    }
                    game.step(actor, a).unwrap();
                }
                let shares = if game.phase == Phase::Finished {
                    let mut shares = [0.; 5];
                    for &i in &game.winners {
                        shares[i] = 1. / game.winners.len() as f32;
                    }
                    z[s][5] += w;
                    shares
                } else {
                    let p = Position::new(&game.observe(Some(0)));
                    table.start(4, p.score, game.turn)
                };
                z[s][0] += w * shares[0] as f64;
                z[s][1] += w * shares[1] as f64;
                z[s][2] += w * f64::from(game.players[0].hp > 0);
            }
        }
    }
    println!(
        "{}",
        json!({"id":case.id,"hands":b.hypotheses.len(),"baseline":baseline,"samples":samples,"control":control,
        "openings":(1..=8).map(|s|json!({"spell":s,"hit":b.probabilities()[s],
            "self":z[s][0],"next":z[s][1],"survive":z[s][2],"guess":z[s][3]/z[s][4],
            "next_turn":z[s][4],"next_actions":actions[s],"finished":z[s][5]})).collect::<Vec<_>>()})
    );
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let entries: Vec<_> = args[1].split(',').map(|name| Entry::new(name, 4)).collect();
    assert_eq!(entries.len(), 4);
    let table = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let seed = args[2].parse::<u64>().unwrap();
    let samples = args[3].parse::<usize>().unwrap();
    let control = args.get(4).is_some_and(|s| s == "neutral");
    for line in std::io::stdin().lock().lines() {
        let case: Case = serde_json::from_str(&line.unwrap()).unwrap();
        eval(&case, &entries, &table, seed, samples, control);
    }
}

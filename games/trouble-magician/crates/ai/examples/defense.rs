//! Stress the listener in critical four-seat finishes. Compare the same
//! possible public miss when (a) the dragon is in the listener's hand and
//! (b) the previous player really guessed wrong. Change only the listener's
//! prior on that update. Measure to the end of the round with a common table.
//! defense LOG.jsonl OUT.jsonl COUNT WORKERS POLICY [--contexts]
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::{Bot, Entry};
use magician_ai::{
    belief, features,
    insight::{
        equity::{Position, Table},
        signal,
    },
    policy::action_id,
};
use magician_engine::{Action, Game, Phase};
use serde_json::json;
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};

const PRIOR: [f64; 7] = [0., 0.02, 0.06, 0.12, 0.25, 0.50, 1.];
const CONDITIONAL: [f64; 4] = [0.02, 0.04, 0.08, 0.12];

fn play<'a>(g: &Game, source: &[Bot<'a>], option: &'a Entry, table: &Table) -> [f64; 4] {
    let mut game = g.clone();
    let mut players = source.to_vec();
    let next = game.turn;
    let default = players[next].cfg;
    players[next].cfg = option;
    players[next].observe(&game.observe(Some(next)));
    players[next].cfg = default;
    let view = game.observe(Some(next));
    let corrected = players[next].decision_belief(&view);
    let p = corrected
        .as_ref()
        .unwrap_or_else(|| players[next].agent.belief.as_ref().unwrap())
        .probabilities()[1];
    let reply = players[next].act(&view);
    let called = action_id(&reply);
    let hp = game.players[next].hp;
    game.step(next, reply).unwrap();
    let loss = hp.saturating_sub(game.players[next].hp);
    while game.result.is_none() {
        for (i, bot) in players.iter_mut().enumerate() {
            bot.observe(&game.observe(Some(i)));
        }
        let t = game.turn;
        let action = players[t].act(&game.observe(Some(t)));
        game.step(t, action).unwrap();
    }
    let reward = if game.phase == Phase::Finished {
        f64::from(game.winners.contains(&next)) / game.winners.len() as f64
    } else {
        let pos = Position::new(&game.observe(Some(0)));
        f64::from(table.start(4, pos.score, game.turn)[next])
    };
    [p, called as f64, loss as f64, reward]
}

struct Study {
    policy: Entry,
    variations: Vec<Entry>,
    contexts: &'static [f64],
    table: Table,
}
impl Study {
    fn record(&self, r: &round4::Record, out: &mut Vec<u8>) -> usize {
        let mut cases = vec![];
        r.replay(|g, _, id| {
            if g.phase != Phase::Playing
                || g.cast_count != 0
                || g.players[g.turn].hp <= 3
                || g.board[1] != 0
            {
                return;
            }
            let next = (g.turn + 1) % 4;
            let v = g.observe(Some(next));
            let target = &g.players[next];
            if target.score + (target.secrets.len() as u32) < 5
                || (target.hand.iter().sum::<u8>() != 1
                    && g.players
                        .iter()
                        .enumerate()
                        .all(|(i, p)| i == next || p.hp > 3))
                || belief::unseen(&v, next).unwrap()[1] == 0
            {
                return;
            }
            let feint = target.hand[1] == 1;
            if if feint {
                signal::threatened(&g.observe(Some(g.turn)), &self.table)
            } else {
                id == 1
            } {
                cases.push((g.sequence, feint));
            }
        });
        if cases.is_empty() {
            return 0;
        }
        let mut game = round4::start(4, r.seed);
        let mut actors: Vec<_> = (0..4)
            .map(|i| {
                self.policy
                    .spawn(r.seed.wrapping_mul(17_994_403) ^ (33_881 * (i as u64 + 1)))
            })
            .collect();
        let mut at = 0;
        for &(seq, feint) in &cases {
            while at <= seq {
                if at > 0 {
                    let act = features::action(r.actions[at as usize - 1] as usize).unwrap();
                    game.step(game.turn, act).unwrap();
                }
                for (i, bot) in actors.iter_mut().enumerate() {
                    bot.observe(&game.observe(Some(i)));
                }
                at += 1;
            }
            let mut branch = game.clone();
            let next = (branch.turn + 1) % 4;
            branch.step(branch.turn, Action::Cast { spell: 1 }).unwrap();
            assert_eq!(
                branch.last_transition.as_ref().unwrap().success,
                Some(false)
            );
            assert_eq!(branch.turn, next);
            let mut baseline = actors.clone();
            for (i, bot) in baseline.iter_mut().enumerate() {
                if i != next {
                    bot.observe(&branch.observe(Some(i)));
                }
            }
            let arms = self
                .variations
                .iter()
                .map(|hypothesis| play(&branch, &baseline, hypothesis, &self.table))
                .collect::<Vec<_>>();
            serde_json::to_writer(
                &mut *out,
                &json!({"seed":r.seed,"seq":seq,"feint":feint,
                "prior":PRIOR,"conditional":self.contexts,"outcomes":arms,"hp":game.players[next].hp}),
            )
            .unwrap();
            out.push(b'\n');
        }
        cases.len()
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let n: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    assert!(workers > 0 && n > 0);
    let contexts: &[f64] = if args.iter().any(|s| s == "--contexts") {
        &CONDITIONAL
    } else {
        &[]
    };
    let study = &Study {
        policy: Entry::new(&args[5], 4),
        contexts,
        variations: PRIOR
            .into_iter()
            .map(|v| (v, false))
            .chain(contexts.iter().map(|&v| (v, true)))
            .map(|(v, contextual)| {
                let mut e = Entry::new(&args[5], 4);
                e.observer.as_mut().unwrap().bluff = v;
                e.observer.as_mut().unwrap().contextual = contextual;
                e
            })
            .collect(),
        table: round4::training_table(),
    };
    let mut lines = BufReader::new(File::open(&args[1]).unwrap())
        .lines()
        .take(n);
    let mut out = BufWriter::new(File::create_new(&args[2]).unwrap());
    let start = Instant::now();
    let mut games = 0;
    let mut cases = 0;
    loop {
        let part = lines
            .by_ref()
            .take(96 * workers)
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        if part.is_empty() {
            break;
        }
        games += part.len();
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for chunk in part.chunks(96) {
                jobs.push(scope.spawn(move || {
                    let mut buf = vec![];
                    let mut total = 0;
                    for line in chunk {
                        total += study.record(&serde_json::from_str(line).unwrap(), &mut buf);
                    }
                    (buf, total)
                }));
            }
            for job in jobs {
                let (rows, amount) = job.join().unwrap();
                cases += amount;
                out.write_all(&rows).unwrap();
            }
        });
        out.flush().unwrap();
        eprintln!(
            "{games}/{n}, {cases} critical misses, {:.2}s",
            start.elapsed().as_secs_f64()
        );
    }
    assert_eq!(games, n);
}

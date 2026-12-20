//! Offline intervention labels for the final-round dragon decision.
//! feint_data IN.jsonl OUT.bin COUNT WORKERS [POLICY_PREFIX] [--dice] [--light]
//! Each label uses the same real deal and initial engine stream. The actor
//! sees only their own view. Hidden data are accessed by the scorekeeper.
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use entrant::{Bot, Entry};
use magician_ai::{
    features,
    insight::{
        equity::{Position, Table},
        feint, signal,
    },
    policy::action_id,
};
use magician_engine::{Action, Game, Phase};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};

fn outcome(
    start: &Game,
    players: &[Bot<'_>],
    action: Action,
    ignore: bool,
    table: &Table,
) -> [u8; 6] {
    let caller = start.turn;
    let target = (caller + 1) % 4;
    let mut g = start.clone();
    let mut bots = players.to_vec();
    g.step(g.turn, action).unwrap();
    let mut steps = 0;
    let mut guess = None;
    let mut reply = None;
    while g.result.is_none() {
        for (i, bot) in bots.iter_mut().enumerate() {
            bot.observe_control(&g.observe(Some(i)), ignore && steps == 0 && i == target);
        }
        let seat = g.turn;
        let choice = bots[seat].act(&g.observe(Some(seat)));
        if seat == target && reply.is_none() {
            reply = Some(action_id(&choice));
            let adjusted = bots[seat].decision_belief(&g.observe(Some(seat)));
            let b = adjusted
                .as_ref()
                .unwrap_or_else(|| bots[seat].agent.belief.as_ref().unwrap());
            guess = Some(b.probabilities()[1]);
        }
        g.step(seat, choice).unwrap();
        steps += 1;
        assert!(steps < 1024);
    }
    let terminal = g.phase == Phase::Finished;
    let values = if terminal {
        let mut a = [0.; 5];
        for &seat in &g.winners {
            a[seat] = 1. / g.winners.len() as f32;
        }
        a
    } else {
        table.start(4, Position::new(&g.observe(Some(0))).score, g.turn)
    };
    [
        (values[caller] * 255.).round() as u8,
        (values[target] * 255.).round() as u8,
        u8::from(reply == Some(1)),
        (guess.unwrap_or(0.) * 255.).round() as u8,
        u8::from(terminal),
        reply.unwrap_or_default() as u8,
    ]
}
struct Teacher {
    guard: Entry,
    trusting: Entry,
    table: Table,
    dice: bool,
}

/// Offline variance reduction. Sample one continuation stream for each
/// possible first die face, using the engine itself to stratify. The normal
/// and all four alternative branches start with the same three streams.
/// No generator state is visible to a bot or included in a training row.
fn stratify(g: &Game, seed: u64) -> [Game; 3] {
    let mut streams = [None, None, None];
    let mut key = seed.wrapping_mul(0xc13f_ac4c_8275_c30b) ^ g.sequence;
    for _ in 0..256 {
        key = key
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let mut test = g.clone();
        test.rng = key;
        test.step(g.turn, Action::Cast { spell: 1 }).unwrap();
        let loss = g.players[g.turn].hp - test.players[g.turn].hp;
        assert!(matches!(loss, 1..=3) && test.turn == (g.turn + 1) % 4);
        streams[loss as usize - 1].get_or_insert(key);
        if streams.iter().all(Option::is_some) {
            break;
        }
    }
    streams.map(|rng| {
        let mut start = g.clone();
        start.rng = rng.expect("incomplete stratified dice");
        start
    })
}

impl Teacher {
    fn collect(&self, r: round4::Record, out: &mut Vec<u8>) {
        if r.styles.len() != 4 {
            return;
        }
        let mut cases = vec![];
        r.replay(|g, _, _| {
            if g.phase == Phase::Playing
                && g.cast_count == 0
                && g.players[g.turn].hp > 3
                && signal::threatened(&g.observe(Some(g.turn)), &self.table)
            {
                cases.push((g.turn, g.sequence));
            }
        });
        if cases.is_empty() {
            return;
        }
        let seed = |i: usize| r.seed.wrapping_mul(17_994_403) ^ (33_881 * (i as u64 + 1));
        let mut bots: Vec<_> = (0..4).map(|i| self.guard.spawn(seed(i))).collect();
        let mut listeners: Vec<_> = (0..4)
            .map(|i| {
                cases
                    .iter()
                    .any(|&(a, _)| (a + 1) % 4 == i)
                    .then(|| self.trusting.spawn(seed(i)))
            })
            .collect();
        let mut g = round4::start(4, r.seed);
        let mut frames = 0;
        for (seat, seq) in cases {
            while frames <= seq {
                if frames > 0 {
                    g.step(
                        g.turn,
                        features::action(r.actions[frames as usize - 1] as usize).unwrap(),
                    )
                    .unwrap();
                }
                for (i, bot) in bots.iter_mut().enumerate() {
                    let view = g.observe(Some(i));
                    bot.observe(&view);
                    if let Some(other) = &mut listeners[i] {
                        other.observe(&view);
                    }
                }
                frames += 1;
            }
            assert_eq!(g.sequence, seq);
            assert_eq!(g.turn, seat);
            let o = g.observe(Some(seat));
            let bot = &bots[seat];
            let adjusted = bot.decision_belief(&o);
            let belief = adjusted
                .as_ref()
                .unwrap_or_else(|| bot.agent.belief.as_ref().unwrap());
            let d = bot.plan(&o, belief, self.guard.search.unwrap());
            assert!((2..=8).contains(&d.choice));
            let x = feint::features(&o, belief, &bot.observer, &self.table, &d);
            out.extend(x.map(|v| (v * 255.).round() as u8));
            // Finish encoding before exposing any payoff or behavior labels.
            let next = (seat + 1) % 4;
            let mut trusting = bots.clone();
            trusting[next] = listeners[next].as_ref().unwrap().clone();
            let normal = features::action(d.choice).unwrap();
            let dragon = Action::Cast { spell: 1 };
            let stratified = self.dice.then(|| stratify(&g, r.seed));
            for (players, action, ignore) in [
                (&trusting, &normal, false),
                (&bots, &normal, false),
                (&trusting, &dragon, false),
                (&bots, &dragon, false),
                (&trusting, &dragon, true),
            ] {
                if let Some(streams) = &stratified {
                    let y = streams
                        .each_ref()
                        .map(|start| outcome(start, players, action.clone(), ignore, &self.table));
                    for i in 0..5 {
                        let sum: u16 = y.iter().map(|label| u16::from(label[i])).sum();
                        // Calls and terminal outcomes are counts out of three.
                        out.push(if matches!(i, 2 | 4) {
                            sum as u8
                        } else {
                            ((sum + 1) / 3) as u8
                        });
                    }
                    out.push(y[0][5]);
                } else {
                    out.extend(outcome(&g, players, action.clone(), ignore, &self.table));
                }
            }
            out.extend([r.styles[seat], r.styles[next] | (u8::from(self.dice) << 7)]);
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let size: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    assert!(workers > 0 && size > 0);
    let prefix = args[5..]
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .map(String::as_str)
        .unwrap_or("route--68:reach:candidate:v2:");
    let guard = if args.iter().any(|v| v == "--light") {
        "guard-light"
    } else {
        "guard"
    };
    let teacher = &Teacher {
        guard: Entry::new(&format!("{prefix}{guard}"), 4),
        trusting: Entry::new(&format!("{prefix}mix"), 4),
        table: Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap(),
        dice: args.iter().any(|v| v == "--dice"),
    };
    let mut lines = BufReader::new(File::open(&args[1]).unwrap())
        .lines()
        .take(size);
    let mut out = BufWriter::new(File::create_new(&args[2]).unwrap());
    let start = Instant::now();
    let mut seen = 0;
    let mut cases = 0;
    loop {
        let parts = lines
            .by_ref()
            .take(workers * 160)
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        if parts.is_empty() {
            break;
        }
        seen += parts.len();
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for chunk in parts.chunks(160) {
                jobs.push(scope.spawn(move || {
                    let mut batch = vec![];
                    for line in chunk {
                        teacher.collect(serde_json::from_str(line).unwrap(), &mut batch);
                    }
                    batch
                }));
            }
            for job in jobs {
                let data = job.join().unwrap();
                assert_eq!(data.len() % (feint::INPUT + 32), 0);
                cases += data.len() / (feint::INPUT + 32);
                out.write_all(&data).unwrap();
            }
        });
        out.flush().unwrap();
        eprintln!(
            "{seen}/{size}, {cases} positions, {:.2}s",
            start.elapsed().as_secs_f64()
        );
    }
    assert_eq!(seen, size);
}

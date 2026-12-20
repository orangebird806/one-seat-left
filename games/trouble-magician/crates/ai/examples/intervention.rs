//! Same-state, same-randomness intervention on the feints actually selected.
//! intervention HISTORY OUTPUT GAMES WORKERS CALLER TRUSTING DEFENSIVE
//! The optional TM_CHECK_EMBEDDED flag replays every selected call using the
//! deployed expert too. The caller argument omits the "signal:" prefix.
#[path = "round4/branches.rs"]
mod branches;
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use branches::{initial, play, restore};
use entrant::Entry;
use magician_ai::{
    Agent, Version, features,
    insight::{equity::Table, signal},
    policy::action_id,
};
use magician_engine::{Action, Phase};
use round4::Record;
use serde_json::json;
use std::{
    env,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};

struct Experiment {
    speaker: Entry,
    ordinary: Entry,
    listeners: [Entry; 3],
    table: Table,
    check: bool,
    timing: bool,
    compare_all: bool,
}
impl Experiment {
    fn record(&self, r: &Record, buf: &mut Vec<u8>) -> (usize, usize) {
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
        let mut selected = 0;
        for &(a, seq) in &cases {
            let b = (a + 1) % 4;
            let (g, mut speaker) = restore(r, seq, a, &self.speaker);
            let o = g.observe(Some(a));
            let dragon = Action::Cast { spell: 1 };
            assert_eq!(o.turn, a);
            assert_eq!(
                speaker.agent.belief.as_ref().unwrap().probabilities()[1],
                0.
            );
            let before = Instant::now();
            let played = speaker.act(&o);
            if self.timing {
                eprintln!(
                    "action {} {} {} {:.3}",
                    r.seed,
                    seq,
                    o.deck_count,
                    before.elapsed().as_secs_f64() * 1000.
                );
            }
            // Check abstentions as well. Verifying only selected cases
            // would miss extra bluffs chosen by the shipped agent.
            if self.check {
                let mut game = round4::start(4, r.seed);
                let mut agent = Agent::new(Version::Expert4, initial(r.seed, a), 5);
                for &action in &r.actions[..seq as usize] {
                    agent.observe(&game.observe(Some(a))).unwrap();
                    game.step(game.turn, features::action(action as usize).unwrap())
                        .unwrap();
                }
                let d = agent.decide(&game.observe(Some(a))).unwrap();
                assert_eq!(d.action, played, "seed {}, decision {seq}", r.seed);
                assert_eq!(d.probabilities[1], 0.);
                let adjusted = speaker.decision_belief(&o);
                let view = adjusted
                    .as_ref()
                    .unwrap_or_else(|| speaker.agent.belief.as_ref().unwrap());
                assert_eq!(d.probabilities, view.probabilities());
            }
            let chosen = played == dragon;
            if !chosen && !self.compare_all {
                continue;
            }
            if chosen {
                assert!(speaker.forecast.unwrap().advisable());
                selected += 1;
            }
            let mut normal = speaker.clone();
            normal.cfg = &self.ordinary;
            let usual = normal.act(&o);
            assert_ne!(usual, dragon);
            if !chosen {
                assert_eq!(played, usual);
            }
            let mut players: Vec<_> = (0..4)
                .map(|i| {
                    if i == a || i == b {
                        speaker.clone()
                    } else {
                        restore(r, seq, i, &self.speaker).1
                    }
                })
                .collect();
            let mut branches = serde_json::Map::new();
            for (name, entry) in ["trust", "guard", "r3"].into_iter().zip(&self.listeners) {
                players[b] = restore(r, seq, b, entry).1;
                let ordinary = play(&g, &players, usual.clone(), false, 1);
                let feint = play(&g, &players, dragon.clone(), false, 1);
                let ignored = play(&g, &players, dragon.clone(), true, 1);
                assert_eq!(feint["damage"], ignored["damage"]);
                assert!(feint["reply"].is_number() && ignored["reply"].is_number());
                branches.insert(
                    name.into(),
                    json!({"ordinary":ordinary,"feint":feint,"ignore":ignored}),
                );
            }
            let row = json!({"seed":r.seed,"seq":seq,"history":&r.actions[..seq as usize],
                "round":o.round,"actor":a,"target":b,"hand":o.players[b].hand,
                "hp":o.players.iter().map(|p|p.hp).collect::<Vec<_>>(),
                "scores":o.players.iter().map(|p|p.score).collect::<Vec<_>>(),
                "deck":o.deck_count,"usual_action":action_id(&usual),"forecast":speaker.forecast,
                "chosen":chosen,
                "branches":branches});
            serde_json::to_writer(&mut *buf, &row).unwrap();
            buf.push(b'\n');
        }
        (cases.len(), selected)
    }
}
fn main() {
    let args: Vec<_> = env::args().collect();
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let exp = Experiment {
        speaker: Entry::new(&format!("signal:{}", args[5]), 4),
        ordinary: Entry::new(&args[5], 4),
        listeners: [
            Entry::new(&args[6], 4),
            Entry::new(&args[7], 4),
            Entry::new("r3", 4),
        ],
        table: Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap(),
        check: env::var_os("TM_CHECK_EMBEDDED").is_some(),
        timing: env::var_os("TM_PROFILE_ACTIONS").is_some(),
        compare_all: args.get(8).is_some_and(|arg| arg == "--all"),
    };
    assert!(exp.ordinary.observer.is_some() && !exp.ordinary.tells);
    assert!(exp.listeners[..2].iter().all(|e| e.observer.is_some()));
    let mut out = BufWriter::new(File::create_new(&args[2]).unwrap());
    let mut input = BufReader::new(File::open(&args[1]).unwrap())
        .lines()
        .take(games);
    let begin = Instant::now();
    let (mut seen, mut count, mut selected) = (0, 0, 0);
    loop {
        let lines: Vec<_> = input
            .by_ref()
            .take(100 * workers)
            .map(Result::unwrap)
            .collect();
        if lines.is_empty() {
            break;
        }
        std::thread::scope(|s| {
            let mut jobs = vec![];
            for chunk in lines.chunks(100) {
                let e = &exp;
                jobs.push(s.spawn(move || {
                    let mut buf = vec![];
                    let (mut c, mut n) = (0, 0);
                    for line in chunk {
                        let r: Record = serde_json::from_str(line).unwrap();
                        assert_eq!(r.styles.len(), 4);
                        let (eligible, chosen) = e.record(&r, &mut buf);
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
        seen += lines.len();
        eprintln!(
            "{seen}/{games}, {count} eligible, {selected} chosen, {:.2}s",
            begin.elapsed().as_secs_f64()
        );
    }
    assert_eq!(seen, games);
    serde_json::to_writer(
        &mut out,
        &json!({"matches":seen,"eligible":count,"selected":selected,
        "all_positions":exp.compare_all,"checked_embedded":exp.check,"policies":&args[5..=7]}),
    )
    .unwrap();
    writeln!(out).unwrap();
    out.flush().unwrap();
}

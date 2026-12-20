//! For actual decisions to stop, replace just that move with a deliberate
//! non-dragon miss. Play out the full match under each treatment.
//! pass_replay IN.jsonl OUT.jsonl POLICY
#[path = "round4/branches.rs"]
mod branches;
#[path = "round4/entrant.rs"]
mod entrant;
#[path = "round4/pass.rs"]
mod pass;
mod round4;
use entrant::Entry;
use magician_engine::{Action, Phase};
use serde_json::json;
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let table = round4::training_table();
    let entry = Entry::new(&args[3], 4);
    let old = Entry::new("r3", 4);
    let mut out = BufWriter::new(File::create_new(&args[2]).unwrap());
    let mut total = 0;
    let mut selected = 0;
    for line in BufReader::new(File::open(&args[1]).unwrap()).lines() {
        let record: round4::Record = serde_json::from_str(&line.unwrap()).unwrap();
        if record.styles.len() != 4 {
            continue;
        }
        total += 1;
        let mut cases = vec![];
        record.replay(|g, _, a| {
            if g.phase != Phase::Playing || a != 0 || g.players[g.turn].hp < 2 {
                return;
            }
            let o = g.observe(Some(g.turn));
            let unseen = magician_ai::belief::unseen(&o, g.turn).unwrap();
            if let Some(spell) = pass::target(&o, &unseen, &table) {
                cases.push((g.turn, g.sequence, spell));
            }
        });
        for (actor, seq, spell) in cases {
            let (g, mut caster) = branches::restore(&record, seq, actor, &entry);
            let next = (actor + 1) % 4;
            let choice = caster.act(&g.observe(Some(actor)));
            let mut players: Vec<_> = (0..4)
                .map(|i| branches::restore(&record, seq, i, &entry).1)
                .collect();
            let mut arms = serde_json::Map::new();
            for (name, target) in [("strong", &entry), ("r3", &old)] {
                players[next] = branches::restore(&record, seq, next, target).1;
                let go = |action, off| branches::play(&g, &players, action, off, spell);
                let stop = go(Action::Stop, false);
                let bluff = Action::Cast { spell: spell as u8 };
                let feint = go(bluff.clone(), false);
                let ignore = go(bluff, true);
                assert_eq!(feint["damage"], 1);
                assert_eq!(feint["damage"], ignore["damage"]);
                let ordinary = if choice == Action::Stop {
                    stop.clone()
                } else {
                    go(choice.clone(), false)
                };
                arms.insert(
                    name.into(),
                    json!({"stop":stop,"ordinary":ordinary,"feint":feint,"ignore":ignore}),
                );
            }
            let row = json!({"seed":record.seed,"sequence":seq,"actor":actor,"spell":spell,
                "choice":magician_ai::policy::action_id(&choice),"hp":g.players[actor].hp,"branches":arms});
            serde_json::to_writer(&mut out, &row).unwrap();
            out.write_all(b"\n").unwrap();
            selected += 1;
        }
    }
    eprintln!("{total} matches, {selected} stops facing a unique winning spell");
}

//! Count legal opportunities from recorded matches, without choosing an action.
#[path = "round4/pass.rs"]
mod pass;
mod round4;
use magician_ai::belief;
use magician_engine::Phase;
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

fn main() {
    let table = round4::training_table();
    for path in std::env::args().skip(1) {
        let mut chances = [0; 9];
        let mut stops = [0; 9];
        let mut hp = [0; 7];
        let mut missed = [0; 9];
        let mut matches = 0;
        for line in BufReader::new(File::open(&path).unwrap()).lines() {
            let r: round4::Record = serde_json::from_str(&line.unwrap()).unwrap();
            if r.styles.len() != 4 {
                continue;
            }
            matches += 1;
            r.replay(|g, _, a| {
                if g.phase != Phase::Playing || g.cast_count == 0 || g.players[g.turn].hp < 2 {
                    return;
                }
                let o = g.observe(Some(g.turn));
                let unseen = belief::unseen(&o, g.turn).unwrap();
                if let Some(s) = pass::target(&o, &unseen, &table) {
                    chances[s] += 1;
                    if a == 0 {
                        stops[s] += 1;
                        hp[g.players[g.turn].hp as usize] += 1;
                    } else if a as usize == s {
                        missed[s] += 1;
                    }
                }
            });
        }
        println!(
            "{path}: {matches} matches, eligible {chances:?}, followed by a stop {stops:?}, HP {hp:?}, observed false calls {missed:?}"
        );
    }
}

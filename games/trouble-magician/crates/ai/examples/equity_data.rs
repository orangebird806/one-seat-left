//! Records transitions across rounds, with scores rotated to the starter.
//! equity_data OUT.bin RECORD1.jsonl [...]
//! Classification of policies and match winners is strictly offline.
mod round4;
use magician_engine::Phase;
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mut out = BufWriter::new(File::create_new(&args[1]).unwrap());
    for file in &args[2..] {
        let mut total = 0;
        let mut rounds = 0;
        for line in BufReader::new(File::open(file).unwrap()).lines() {
            let r: round4::Record = serde_json::from_str(&line.unwrap()).unwrap();
            if !r.styles.iter().any(|&i| i >= 16) {
                continue;
            }
            let n = r.styles.len();
            let mut g = round4::start(n, r.seed);
            let mut cases = vec![];
            let mut starter = 0;
            let mut before = [0; 5];
            for action in r.actions {
                g.step(
                    g.turn,
                    magician_ai::features::action(action as usize).unwrap(),
                )
                .unwrap();
                if !matches!(g.phase, Phase::RoundEnd | Phase::Finished) {
                    continue;
                }
                let mut row = [0u8; 32];
                row[0] = n as u8;
                row[1] = g.round as u8;
                row[2] = starter as u8;
                row[3] = ((g.turn + n - starter) % n) as u8;
                row[4] = u8::from(g.phase == Phase::Finished);
                for i in 0..n {
                    let seat = (starter + i) % n;
                    row[5] |= u8::from(round4::uses_turn_search(r.styles[seat])) << i;
                    row[6] |= u8::from(r.styles[seat] >= 16) << i;
                    row[8 + i] = before[seat];
                    before[seat] = g.players[seat].score as u8;
                    row[13 + i] = before[seat];
                    row[18 + i] = g.players[seat].hp;
                    row[23 + i] = r.styles[seat];
                }
                row[28..].copy_from_slice(&(r.seed as u32).to_le_bytes());
                starter = g.turn;
                cases.push(row);
            }
            assert_eq!(g.phase, Phase::Finished);
            for mut row in cases {
                for &winner in &g.winners {
                    row[7] |= 1 << ((winner + n - row[2] as usize) % n);
                }
                out.write_all(&row).unwrap();
                rounds += 1;
            }
            total += 1;
        }
        out.flush().unwrap();
        eprintln!("{file}: {total} matches, {rounds} rounds");
    }
}

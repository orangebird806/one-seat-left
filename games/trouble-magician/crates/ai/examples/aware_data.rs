//! Reconstruct the handoff context of each record_search sample from the
//! corresponding public replay. Keep labels separate from all input features.
//! aware_data [--all|--reach|--split|--response|--response-val] NEW.bin SEARCH_PREFIX [SEARCH_PREFIX ...]
mod round4;
use magician_ai::insight::{History, awareness::Clues, reach, response::Outcomes, value};
use magician_engine::{Action, Phase};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Write},
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let table = round4::training_table();
    let all = args[1] == "--all";
    let validation = args[1] == "--response-val";
    let response = validation || args[1] == "--response";
    let split = args[1] == "--split";
    let whole = split || args[1] == "--reach";
    let at = if all || response || whole { 2 } else { 1 };
    assert!(
        !validation || args[at] != "-",
        "response validation also needs an outcomes file"
    );
    let mut out = round4::output(&args[at]);
    let mut outcomes = validation
        .then(|| BufWriter::new(File::create_new(format!("{}.outcomes", args[at])).unwrap()));
    for prefix in &args[at + 1..] {
        let mut input = BufReader::new(File::open(format!("{prefix}.bin")).unwrap());
        let mut count = 0;
        for line in BufReader::new(File::open(format!("{prefix}.jsonl")).unwrap()).lines() {
            let r: round4::Record = serde_json::from_str(&line.unwrap()).unwrap();
            let mut h = History::default();
            let mut step = 0;
            r.replay(|g, _, id| {
                step += 1;
                if all || g.players.len() == 4 {
                    h.update(&g.observe(None));
                }
                let Some(t) = &g.last_transition else {
                    return;
                };
                if g.phase != Phase::Playing
                    || r.styles[t.player] < 16
                    || (t.success != Some(false) && t.action != Action::Stop)
                {
                    return;
                }
                let mut x = [0; value::INPUT];
                let mut labels = [0; 32];
                input.read_exact(&mut x).unwrap();
                input.read_exact(&mut labels).unwrap();
                let n = labels[28] as usize;
                assert_eq!(n, g.players.len());
                assert_eq!(labels[29], r.styles[t.player]);
                if !all && n != 4 {
                    return;
                }
                let o = g.observe(Some(t.player));
                let clues = Clues::new(&o, &h);
                for j in 0..n {
                    let p = &o.players[(t.player + j) % n];
                    assert_eq!(labels[20 + j], p.score as u8);
                    assert_eq!(x[16 + 40 * j + 3], p.hand_count * 51);
                }
                let mut input = x.map(|v| v as f32 / 255.);
                round4::revalue(&o, &table, &mut input, &mut labels);
                if response {
                    assert!((1..=8).contains(&id));
                    assert_eq!(labels[30..], [0, 0]);
                    let branch = Outcomes::new(&input, &table);
                    let chance = branch.end[id as usize - 1];
                    // Only D3 can have a fractional probability of ending
                    // the round. An owl that empties the hand is terminal
                    // after choosing a stone, independently of its face.
                    let ends = if chance == 0. || chance == 1. {
                        chance == 1.
                    } else {
                        assert_eq!(id, 1);
                        let mut after = g.clone();
                        after.step(g.turn, Action::Cast { spell: id }).unwrap();
                        after.result.is_some()
                    };
                    labels[30] = id - 1;
                    labels[31] = u8::from(ends);
                    if let Some(data) = &mut outcomes {
                        for v in branch.end.iter().chain(&branch.gain) {
                            data.write_all(&v.to_le_bytes()).unwrap();
                        }
                    }
                }
                if whole {
                    let range = reach::Range::new(&input, &table);
                    let features = range.expand(&clues.expand(&input, &table));
                    out.write_all(&features.map(|v| (v * 255.).round() as u8))
                        .unwrap();
                    // Read the continuation only AFTER encoding all features.
                    round4::label_reply(g, t.player, &r.actions[step - 1..], &range, &mut labels);
                } else if all {
                    let features = clues.expand_all(&input, n, &table);
                    out.write_all(&features.map(|v| (v * 255.).round() as u8))
                        .unwrap();
                } else {
                    let features = clues.expand(&input, &table);
                    out.write_all(&features.map(|v| (v * 255.).round() as u8))
                        .unwrap();
                }
                if split {
                    round4::split_reply(&mut out, g, &input, &table, &mut labels);
                } else {
                    out.write_all(&labels).unwrap();
                }
                count += 1;
            });
        }
        assert_eq!(input.read(&mut [0]).unwrap(), 0);
        out.flush().unwrap();
        eprintln!("{prefix} produced {count} handoffs");
    }
    out.flush().unwrap();
    if let Some(mut data) = outcomes {
        data.flush().unwrap();
    }
}

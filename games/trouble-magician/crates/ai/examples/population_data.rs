//! population_data TABLE.bin PREFIX OUT.bin
//! population_data scan PREFIX OUT.bin  (inspect inferred vs actual classes)
//! population_data TABLE.bin|neutral PREFIX OUT.bin --reach
//! population_data neutral PREFIX OUT.bin --static (no style readings)
//! Add --split after --reach or --static to condition on the first spell.
//! Inputs contain only the actor's recorded posterior and observable handoff
//! features. Ground-truth opponent types enter only the offline outcome label.
mod round4;
use magician_ai::insight::{
    History,
    awareness::Clues,
    equity::Position,
    population::{self, Profiles, Readings},
    reach, value,
};
use magician_engine::{Action, Phase};
use std::{
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
};

fn main() {
    let args: Vec<_> = env::args().collect();
    let table = round4::training_table();
    let profiles = match args[1].as_str() {
        "scan" => None,
        "neutral" => Some(Profiles::neutral(&table)),
        path => Some(Profiles::load(&fs::read(path).unwrap()).unwrap()),
    };
    let fixed = args.get(4).is_some_and(|v| v == "--static");
    if fixed {
        assert_eq!(args[1], "neutral");
    }
    let whole = fixed || args.get(4).is_some_and(|v| v == "--reach");
    let split = args.get(5).is_some_and(|v| v == "--split");
    assert!(!split || whole);
    let mut out = round4::output(&args[3]);
    let prefix = &args[2];
    let mut input = BufReader::new(File::open(format!("{prefix}.bin")).unwrap());
    let mut count = 0;
    for line in BufReader::new(File::open(format!("{prefix}.jsonl")).unwrap()).lines() {
        let r: round4::Record = serde_json::from_str(&line.unwrap()).unwrap();
        let mut h = History::default();
        let mut step = 0;
        assert_eq!(r.styles.len(), 4);
        r.replay(|g, _, _| {
            step += 1;
            h.update(&g.observe(None));
            let Some(t) = &g.last_transition else {
                return;
            };
            let me = t.player;
            if g.phase != Phase::Playing
                || r.styles[me] < 16
                || (t.success != Some(false) && t.action != Action::Stop)
            {
                return;
            }
            let mut raw = [0; value::INPUT];
            let mut labels = [0; 32];
            let mut trace = [0; 24];
            input.read_exact(&mut raw).unwrap();
            input.read_exact(&mut labels).unwrap();
            input.read_exact(&mut trace).unwrap();
            assert_eq!(labels[28], 4);
            assert_eq!(labels[29], r.styles[me]);
            for j in 0..4 {
                let player = &g.players[(me + j) % 4];
                assert_eq!(labels[20 + j], player.score as u8);
                assert_eq!(raw[16 + 40 * j + 3], player.hand.iter().sum::<u8>() * 51);
            }
            count += 1;
            let Some(profiles) = &profiles else {
                for j in 0..3 {
                    out.write_all(&[
                        r.styles[(me + j + 1) % 4],
                        g.round as u8,
                        (j + 1) as u8,
                        r.styles[me],
                    ])
                    .unwrap();
                    out.write_all(&trace[j * 8..j * 8 + 8]).unwrap();
                }
                return;
            };
            let readings = Readings(trace);
            let o = g.observe(Some(me));
            let clues = Clues::new(&o, &h);
            let p = Position::new(&o);
            let mut x = raw.map(|v| v as f32 / 255.);
            if fixed {
                round4::revalue(&o, &table, &mut x, &mut labels);
                let range = reach::Range::new(&x, &table);
                let features = range.expand(&clues.expand(&x, &table));
                out.write_all(&features.map(|v| (v * 255.).round() as u8))
                    .unwrap();
                round4::label_reply(g, me, &r.actions[step - 1..], &range, &mut labels);
                if split {
                    round4::split_reply(&mut out, g, &x, &table, &mut labels);
                } else {
                    out.write_all(&labels).unwrap();
                }
                return;
            }
            let observed = table.with_readings(profiles, readings);
            let mut suicide = p;
            suicide.hp[0] = 0;
            let equity = observed.start(4, p.score, 1);
            for (j, &e) in equity[..4].iter().enumerate() {
                x[21 + 40 * j] = e;
            }
            x[7] = equity[0];
            x[13] = p.finish(&observed, 0, true, true)[0];
            x[14] = suicide.finish(&observed, 0, false, false)[0];
            let x = x.map(|v| (v * 255.).round() / 255.);
            let range = whole.then(|| reach::Range::new(&x, &observed));
            if let Some(branches) = &range {
                let features = population::adaptive(&x, &observed, &clues, branches);
                out.write_all(&features.map(|v| (v * 255.).round() as u8))
                    .unwrap();
            } else {
                let features = population::expand(&x, &observed, &clues);
                out.write_all(&features.map(|v| (v * 255.).round() as u8))
                    .unwrap();
            }

            // Hindsight and the future result are labels only.
            let classes = std::array::from_fn(|i| {
                f32::from(round4::uses_turn_search(r.styles[(me + i + 1) % 4]))
            });
            let truth = table.weighted(profiles, readings, classes);
            // For bounded estimates resolve immediate payoffs with the same
            // observed table used to compute the feasible interval. This also
            // prevents rewarding a move for an unobservable opponent label.
            let source = if whole { &observed } else { &truth };
            let shares = source.settle(
                4,
                p.score,
                labels[10..15].try_into().unwrap(),
                labels[15..20].try_into().unwrap(),
                labels[25] as usize,
            );
            for (dst, &s) in labels[..10].as_chunks_mut::<2>().0.iter_mut().zip(&shares) {
                *dst = ((s * 65535.).round() as u16).to_le_bytes();
            }
            labels[30] = classes
                .iter()
                .enumerate()
                .map(|(i, &c)| (c as u8) << i)
                .sum();
            if let Some(range) = range {
                round4::label_reply(g, me, &r.actions[step - 1..], &range, &mut labels);
            }
            if split {
                round4::split_reply(&mut out, g, &x, &observed, &mut labels);
            } else {
                out.write_all(&labels).unwrap();
            }
        });
    }
    assert_eq!(input.read(&mut [0]).unwrap(), 0);
    out.flush().unwrap();
    eprintln!("{prefix} produced {count} handoffs");
}

//! Replay frozen opponents, recording only the evidence available for inverse play.
mod round4;
use magician_ai::{
    belief::Belief,
    insight::{History, calibration, observer, reader},
};
use magician_engine::{Action, Phase};
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
};

fn family(style: u8) -> Option<u8> {
    Some(match style {
        0..=4 => style,
        5 | 7 => 5,
        8..=10 | 16..=21 => 6,
        12..=15 => 7,
        22 => 8,
        23 => 9,
        24 => 10,
        25 => 11,
        _ => return None,
    })
}

/// Offline inverse-play labels. A single viewer at each decision sees
/// exactly what the runtime observer sees. Only the first hypothesis is
/// chosen by the actual deal. Others follow the physical posterior before
/// the new action, including earlier misses and subsequent draws.
fn pairs(r: round4::Record, out: &mut Vec<u8>) {
    assert_eq!(r.styles.len(), 4);
    let mut h = History::default();
    let mut beliefs: [Option<Belief>; 4] = Default::default();
    r.replay(|g, style, id| {
        let obs: [_; 4] = std::array::from_fn(|i| g.observe(Some(i)));
        h.update(&obs[g.turn]);
        for (slot, o) in beliefs.iter_mut().zip(&obs) {
            if let Some(b) = slot {
                b.update(o).unwrap();
                assert_eq!(b.resets, 0);
            } else {
                *slot = Some(Belief::new(o).unwrap());
            }
        }
        if g.phase != Phase::Playing {
            return;
        }
        let Some(label) = family(style) else { return };
        let key = r.seed.wrapping_mul(0xd134_2543_de82_ef95)
            ^ g.sequence.wrapping_mul(0x6a09_e667_f3bc_c909);
        let viewer = (g.turn + 1 + (key % 3) as usize) % 4;
        let b = beliefs[viewer].as_ref().unwrap();
        let actual = g.players[viewer].hand;
        assert!(
            b.hypotheses
                .iter()
                .any(|h| h.hand == actual && h.weight > 0.)
        );
        let [a, c] = calibration::sample_hands(b, key ^ 0xe703_7ed1_a0b4_28db);
        let frame = observer::View::rich(&obs[viewer], g.turn, &h);
        assert!(frame.legal[id as usize]);
        out.extend([label, id, obs[g.turn].minimum, u8::from(frame.legal[0])]);
        for hand in [actual, a, c] {
            out.extend(frame.encode_rich(&hand).map(|x| (x * 255.).round() as u8));
        }
    });
}

fn extract(
    r: round4::Record,
    out: &mut Vec<u8>,
    extended: bool,
    four: bool,
    rich: bool,
    informed: bool,
    sequential: bool,
) {
    let mut h = History::default();
    r.replay(|g, style, id| {
        let o = g.observe(Some(g.turn));
        h.update(&o);
        if g.phase == Phase::Playing {
            if extended {
                let Some(label) = family(style) else { return };
                out.extend([
                    label,
                    id,
                    o.minimum,
                    u8::from(o.legal_actions.contains(&Action::Stop)),
                ]);
                if sequential {
                    let frame = observer::View::sequential(&o, g.turn, &h);
                    out.extend(
                        frame
                            .encode_sequential(&[0; 9])
                            .map(|x| (x * 255.).round() as u8),
                    );
                    // Optional auxiliary targets. Private hand faces are
                    // appended after the last input and never used in play.
                    for threshold in [1, 2] {
                        out.push((1..=8).fold(0, |bits, s| {
                            bits | (u8::from(g.players[g.turn].hand[s] >= threshold) << (s - 1))
                        }));
                    }
                } else if informed {
                    // Sample one possible observer to keep one row per action.
                    // Their actual hidden hand selects the training hypothesis
                    // offline. During play every candidate hand is evaluated.
                    let n = g.players.len();
                    let offset = 1 + (g.sequence.wrapping_add(r.seed) % (n as u64 - 1)) as usize;
                    let viewer = (g.turn + offset) % n;
                    let frame = observer::View::informed(&g.observe(Some(viewer)), g.turn, &h);
                    out.extend(
                        frame
                            .encode_informed(&g.players[viewer].hand)
                            .map(|x| (x * 255.).round() as u8),
                    );
                } else if rich {
                    let frame = observer::View::rich(&o, g.turn, &h);
                    out.extend(frame.encode_rich(&[0; 9]).map(|x| (x * 255.).round() as u8));
                } else if four {
                    let frame = observer::View::detailed(&o, g.turn, &h);
                    out.extend(
                        frame
                            .encode_detailed(&[0; 9])
                            .map(|x| (x * 255.).round() as u8),
                    );
                } else {
                    let frame = observer::View::new(&o, g.turn, &h);
                    out.extend(frame.encode(&[0; 9]).map(|x| (x * 255.).round() as u8));
                }
                return;
            }
            let frame = reader::Frame::new(&o, g.turn, &h);
            out.extend([
                style,
                id,
                o.minimum,
                u8::from(o.legal_actions.contains(&Action::Stop)),
            ]);
            out.extend(frame.encode(&[0; 9]).map(|x| (x * 255.).round() as u8));
        }
    });
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mut lines = BufReader::new(File::open(&args[1]).unwrap()).lines();
    let mut out = round4::output(&args[2]);
    let workers: usize = args[3].parse().unwrap();
    assert!(workers > 0);
    let only_four = args.get(4).is_some_and(|s| s == "four");
    let four = only_four || args.get(4).is_some_and(|s| s == "detailed");
    let informed = args.get(4).is_some_and(|s| s == "informed");
    let sequential = args.get(4).is_some_and(|s| s == "sequential");
    let contrast = args.get(4).is_some_and(|s| s == "pairs");
    let rich = sequential || informed || args.get(4).is_some_and(|s| s == "rich");
    let extended = rich || four || args.get(4).is_some_and(|s| s == "extended");
    let mut rows = 0;
    let mut games = 0;
    loop {
        let parts = lines
            .by_ref()
            .take(workers * 512)
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        if parts.is_empty() {
            break;
        }
        games += parts.len();
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for chunk in parts.chunks(512) {
                jobs.push(scope.spawn(move || {
                    let mut v = vec![];
                    for line in chunk {
                        let record: round4::Record = serde_json::from_str(line).unwrap();
                        if contrast {
                            pairs(record, &mut v);
                        } else if !only_four || record.styles.len() == 4 {
                            extract(record, &mut v, extended, four, rich, informed, sequential);
                        }
                    }
                    v
                }));
            }
            for job in jobs {
                let data = job.join().unwrap();
                rows += data.len()
                    / (if contrast {
                        3 * observer::RICH + 4
                    } else if sequential {
                        observer::SEQUENTIAL + 6
                    } else if informed {
                        observer::INFORMED + 4
                    } else if rich {
                        observer::RICH + 4
                    } else if four {
                        observer::WIDE + 4
                    } else if extended {
                        observer::INPUT + 4
                    } else {
                        reader::INPUT + 4
                    });
                out.write_all(&data).unwrap();
            }
        });
    }
    out.flush().unwrap();
    eprintln!("{games} matches, {rows} action examples");
}

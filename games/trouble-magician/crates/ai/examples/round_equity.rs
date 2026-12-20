//! Compute expected future win shares under the empirical round distribution.
//! Every round increases total points. Solve in descending order of pre-round
//! total, with seats rotated so the starter always has index 0.
mod round4;
use magician_engine::{Game, Phase};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};

#[derive(Default)]
struct Group {
    count: u32,
    shares: [[f64; 5]; 32],
}

type Distribution = BTreeMap<([u8; 5], usize), Group>;

fn record(g: &Game, starter: usize, dist: &mut Distribution) {
    let n = g.players.len();
    let result = g.result.as_ref().unwrap();
    let mut gain = [0; 5];
    let mut hp = [0; 5];
    for i in 0..n {
        let j = (starter + i) % n;
        gain[i] = result.gains[j] as u8;
        hp[i] = g.players[j].hp;
    }
    let group = dist.entry((gain, (g.turn + n - starter) % n)).or_default();
    group.count += 1;
    // Among players reaching the target, compare this round's gain, then HP.
    // Integrate HP ties before discarding the rest of the individual game.
    for (mask, shares) in group.shares.iter_mut().enumerate().take(1 << n).skip(1) {
        let mut best = (0, 0);
        let mut top = 0;
        for i in 0..n {
            if mask & (1 << i) == 0 {
                continue;
            }
            let key = (gain[i], hp[i]);
            if key > best {
                best = key;
                top = 0;
            }
            if key == best {
                top += 1;
            }
        }
        for i in 0..n {
            if mask & (1 << i) != 0 && (gain[i], hp[i]) == best {
                shares[i] += 1. / f64::from(top);
            }
        }
    }
}

/// Rotate both player types and scores when the starter changes. The source
/// policy class is used to group *offline labels* only. Live play integrates
/// these tables over a distribution inferred from witnessed decisions.
fn solve(n: usize, dist: &[Distribution], out: &mut BufWriter<File>) {
    let totals: Vec<f64> = dist
        .iter()
        .map(|d| d.values().map(|g| g.count as u64).sum::<u64>() as f64)
        .collect();
    let mut scores = vec![];
    for code in 0..(1usize << (3 * n)) {
        let mut score = [0u8; 5];
        for (i, s) in score.iter_mut().enumerate().take(n) {
            *s = ((code >> (3 * i)) & 7) as u8;
        }
        scores.push((score.iter().sum::<u8>(), code, score));
    }
    scores.sort_unstable();
    let mut table = vec![vec![[0.; 5]; scores.len()]; dist.len()];
    let first = usize::from(dist.len() > 1);
    for (_, key, pre) in scores.into_iter().rev() {
        for classes in first..dist.len() {
            let mut result = [0.; 5];
            for (&(gains, start), group) in &dist[classes] {
                let mut mask = 0;
                let mut next = 0;
                for i in 0..n {
                    let s = pre[i] + gains[i];
                    mask |= usize::from(s >= 8) << i;
                    if mask == 0 {
                        next |= (s as usize) << (3 * ((i + n - start) % n));
                    }
                }
                if mask == 0 {
                    let later = ((classes >> start) | (classes << (n - start))) & ((1 << n) - 1);
                    for i in 0..n {
                        result[i] +=
                            f64::from(group.count) * table[later][next][(i + n - start) % n];
                    }
                } else {
                    for (a, &b) in result[..n].iter_mut().zip(&group.shares[mask]) {
                        *a += b;
                    }
                }
            }
            for p in &mut result {
                *p /= totals[classes];
            }
            assert!((result.iter().sum::<f64>() - 1.).abs() < 1e-7);
            table[classes][key] = result;
        }
    }
    for i in first..dist.len() {
        eprintln!(
            "{n} players, layout {i:04b}, {} rounds in {} groups, all zero scores {:?}",
            totals[i],
            dist[i].len(),
            &table[i][0][..n]
        );
        for shares in &table[i] {
            for &v in &shares[..n] {
                out.write_all(&(v as f32).to_le_bytes()).unwrap();
            }
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let population = args[1] == "--population";
    let recent = args[1] == "--recent";
    let at = 1 + usize::from(population || recent);
    let mut dist: [Distribution; 4] = Default::default();
    let mut field: [Distribution; 16] = Default::default();
    let mut matches = 0;
    for path in &args[at + 1..] {
        for line in BufReader::new(File::open(path).unwrap()).lines() {
            let r: round4::Record = serde_json::from_str(&line.unwrap()).unwrap();
            let n = r.styles.len();
            if population {
                if n != 4 || !r.styles.iter().any(|&s| s >= 16) {
                    continue;
                }
            } else if recent {
                if !r.styles.iter().all(|&s| s >= 16) {
                    continue;
                }
            } else if !r.styles.iter().all(|&s| s == r.styles[0])
                || ![0, 5, 7].contains(&r.styles[0])
            {
                continue;
            }
            matches += 1;
            let mut g = round4::start(n, r.seed);
            let mut starter = 0;
            for a in r.actions {
                g.step(g.turn, magician_ai::features::action(a as usize).unwrap())
                    .unwrap();
                if matches!(g.phase, Phase::RoundEnd | Phase::Finished) {
                    let d = if population {
                        let mask = (0..4)
                            .map(|j| {
                                usize::from(round4::uses_turn_search(r.styles[(starter + j) % 4]))
                                    << j
                            })
                            .sum::<usize>();
                        &mut field[mask]
                    } else {
                        &mut dist[n - 2]
                    };
                    record(&g, starter, d);
                    starter = g.turn;
                }
            }
        }
    }
    eprintln!("Round distributions from {matches} matches");
    let mut out = BufWriter::new(File::create_new(&args[at]).unwrap());
    if population {
        solve(4, &field, &mut out);
    } else {
        for (i, d) in dist.iter().enumerate() {
            solve(i + 2, std::slice::from_ref(d), &mut out);
        }
    }
}

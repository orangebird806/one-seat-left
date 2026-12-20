//! Offline-only match records. Replay seeds and future actions never enter a policy.
use magician_engine::{Game, Phase};
use serde::{Deserialize, Serialize};

/// A pipe lets the trainer consume each block before the next one is
/// generated. Keep an explicit path for reproducing old tensor exports.
#[allow(dead_code)]
pub fn output(path: &str) -> std::io::BufWriter<Box<dyn std::io::Write>> {
    let sink: Box<dyn std::io::Write> = if path == "-" {
        Box::new(std::io::stdout())
    } else {
        Box::new(std::fs::File::create_new(path).unwrap())
    };
    std::io::BufWriter::with_capacity(256 * 1024, sink)
}

#[derive(Serialize, Deserialize)]
pub struct Record {
    pub seed: u64,
    pub styles: Vec<u8>,
    pub actions: Vec<u8>,
}

pub fn start(n: usize, seed: u64) -> Game {
    let mut game = Game::new(n, seed, 0).unwrap();
    game.events.clear();
    game.record_events = false;
    game
}

impl Record {
    #[allow(dead_code)]
    pub fn replay(&self, mut visit: impl FnMut(&Game, u8, u8)) {
        let mut g = start(self.styles.len(), self.seed);
        for &a in &self.actions {
            visit(&g, self.styles[g.turn], a);
            g.step(g.turn, magician_ai::features::action(a as usize).unwrap())
                .unwrap();
        }
        assert_eq!(g.phase, Phase::Finished);
    }
}

/// Offline class for conditional continuation labels. Includes the first
/// turn-search generation and the more detailed reader labels 22..25.
/// Human-like variations 12..15 are not search.
#[allow(dead_code)]
pub fn uses_turn_search(style: u8) -> bool {
    matches!(style,8..=10|16..=25)
}

/// Resolve only the next seat's actual turn. The observed event must be
/// attainable given the visible hand and the legal spell order.
#[allow(dead_code)]
pub fn label_reply(
    g: &Game,
    me: usize,
    actions: &[u8],
    range: &magician_ai::insight::reach::Range,
    labels: &mut [u8; 32],
) {
    let mut end = g.clone();
    for &a in actions {
        end.step(g.turn, magician_ai::features::action(a as usize).unwrap())
            .unwrap();
        if end.turn != g.turn || end.result.is_some() {
            break;
        }
    }
    let event = match end.result.as_ref().map(|r| r.reason.as_str()) {
        None => 0,
        Some("empty_hand") => 1,
        Some("backfire") => 2,
        Some("knockout") => magician_ai::insight::reach::knockout(
            magician_ai::insight::equity::Position::new(&end.observe(Some(me))).hp,
        ),
        _ => unreachable!(),
    };
    let gain = u16::from_le_bytes([labels[0], labels[1]]) as f32 / 65535.;
    assert!(range.possible[event]);
    assert!(gain >= range.low[event] - 1e-5 && gain <= range.high[event] + 1e-5);
    labels[30] = event as u8;
    labels[31] = actions[0] - 1;
}

/// Append the public opening probabilities and reachable events plus the
/// training targets for an observed reply. Only the labels depend on the
/// opening the player actually chose and on their realized die roll.
#[allow(dead_code)]
pub fn split_reply(
    writer: &mut impl std::io::Write,
    g: &Game,
    x: &[f32; 224],
    table: &magician_ai::insight::equity::Table,
    labels: &mut [u8; 32],
) {
    let replies = magician_ai::insight::reach::Replies::new(x, table);
    let bytes = |v: f32| (255. * v).round() as u8;
    writer.write_all(&replies.extra().map(bytes)).unwrap();
    let first = labels[31] as usize;
    let later = &replies.later[first];
    let chance = replies.end[first];
    let terminal = if chance == 0. || chance == 1. {
        chance == 1.
    } else {
        assert_eq!(first, 0);
        let mut after = g.clone();
        after
            .step(g.turn, magician_engine::Action::Cast { spell: 1 })
            .unwrap();
        after.result.is_some()
    };
    if terminal {
        assert!(labels[30] != 0);
        labels[31] |= 8;
    } else {
        let event = labels[30] as usize;
        assert!(later.possible[event]);
        let gain = u16::from_le_bytes([labels[0], labels[1]]) as f32 / 65535.;
        assert!(gain >= later.low[event] - 1e-5 && gain <= later.high[event] + 1e-5);
    }
    writer.write_all(labels).unwrap();
    for branch in &replies.later {
        writer.write_all(&branch.low.map(bytes)[1..]).unwrap();
        writer.write_all(&branch.high.map(bytes)[1..]).unwrap();
    }
}

/// Regenerate features and future rewards together when using another
/// distribution at the start of a round. No outcomes enter the input.
#[allow(dead_code)]
pub fn training_table() -> magician_ai::insight::equity::Table {
    use magician_ai::insight::equity::Table;
    match std::env::var("TM_STAKES") {
        Ok(path) => Table::load(&std::fs::read(path).unwrap()).unwrap(),
        Err(_) => {
            Table::load(include_bytes!("../../../../models/round4/round-equity.bin")).unwrap()
        }
    }
}
#[allow(dead_code)]
pub fn revalue(
    o: &magician_engine::Observation,
    table: &magician_ai::insight::equity::Table,
    x: &mut [f32; 224],
    labels: &mut [u8; 32],
) {
    let p = magician_ai::insight::equity::Position::new(o);
    let mut suicide = p;
    suicide.hp[0] = 0;
    let q = |v: f32| (v * 255.).round() / 255.;
    let equity = table.start(p.n, p.score, 1);
    for (j, &v) in equity[..p.n].iter().enumerate() {
        x[21 + 40 * j] = q(v);
    }
    x[7] = q(equity[0]);
    x[13] = q(p.finish(table, 0, true, true)[0]);
    x[14] = q(suicide.finish(table, 0, false, false)[0]);
    let shares = table.settle(
        p.n,
        p.score,
        labels[10..15].try_into().unwrap(),
        labels[15..20].try_into().unwrap(),
        labels[25] as usize,
    );
    for (dst, &s) in labels[..10].as_chunks_mut::<2>().0.iter_mut().zip(&shares) {
        *dst = ((s * 65535.).round() as u16).to_le_bytes();
    }
}

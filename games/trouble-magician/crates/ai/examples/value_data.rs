//! After-turn samples from recorded games. The 224 input bytes are captured at
//! handoff. The remaining 32 bytes hold separate labels computed at round end.
mod round4;
use magician_ai::{
    Agent, Version,
    features::action,
    insight::{
        equity::{Position, Table},
        reader::{Memory, Options, Reader},
        value::{Context, Marginals},
    },
};
use magician_engine::{Action, Phase};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    time::Instant,
};

#[path = "round4/sample.rs"]
mod sample;
use sample::Sample;
fn extract(r: round4::Record, model: &Reader, table: &Table, out: &mut Vec<u8>) {
    let n = r.styles.len();
    let opt = Options {
        power: 0.95,
        noise: 0.022,
        ..Default::default()
    };
    let mut agents = vec![Agent::new(Version::Tactician, 0, 1); n];
    let mut mem = vec![Memory::default(); n];
    let mut g = round4::start(n, r.seed);
    let mut pending: Vec<Sample> = vec![];
    for id in r.actions {
        for (i, a) in agents.iter_mut().enumerate() {
            let o = g.observe(Some(i));
            if let Some(b) = &mut a.belief {
                mem[i].observe(b, &o, model, &opt);
            } else {
                mem[i].init(&o);
            }
            a.observe(&o).unwrap();
            if o.phase == Phase::Playing
                && o.last_transition.as_ref().is_some_and(|t| {
                    t.player == i && (t.success == Some(false) || t.action == Action::Stop)
                })
            {
                let b = a.belief.as_ref().unwrap();
                let c = Context::new(&o, &mem[i].history, table);
                let position = Position::new(&o);
                let features = c
                    .encode(position, b.unseen, Marginals::new(b), table)
                    .map(|v| (v * 255.).round() as u8);
                pending.push(Sample {
                    seat: i,
                    position,
                    features,
                });
            }
        }
        g.step(g.turn, action(id as usize).unwrap()).unwrap();
        if g.result.is_some() {
            for row in pending.drain(..) {
                let style = r.styles[row.seat];
                row.label(&g, table, style, out);
            }
        }
    }
    assert_eq!(g.phase, Phase::Finished);
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mut lines = BufReader::new(File::open(&args[1]).unwrap()).lines();
    let mut out = BufWriter::new(File::create_new(&args[2]).unwrap());
    let workers: usize = args[3].parse().unwrap();
    let model = Reader::load(include_bytes!("../../../models/round4/reader-v1.bin")).unwrap();
    let equity = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let mut games = 0;
    let mut rows = 0;
    let begin = Instant::now();
    loop {
        let parts = lines
            .by_ref()
            .take(workers * 200)
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        if parts.is_empty() {
            break;
        }
        games += parts.len();
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for chunk in parts.chunks(200) {
                let model = &model;
                let equity = &equity;
                jobs.push(scope.spawn(move || {
                    let mut v = vec![];
                    for line in chunk {
                        extract(serde_json::from_str(line).unwrap(), model, equity, &mut v);
                    }
                    v
                }));
            }
            for job in jobs {
                let data = job.join().unwrap();
                rows += data.len() / 256;
                out.write_all(&data).unwrap();
            }
        });
        eprintln!(
            "{games} games, {rows} handoffs in {:.2}s",
            begin.elapsed().as_secs_f64()
        );
    }
}

//! Contrast actual hands against independent draws from an observer.
//! calibration_data OBSERVER.bin OUT.bin|- WORKERS LIMIT_PER_FILE [--timeline] [--context EXPOSURE POWER NOISE FORGET] LOG.jsonl [...]
//! Use a zero limit to consume all games in each log.
mod round4;
use magician_ai::{
    belief::Belief,
    insight::{
        calibration,
        observer::{Memory, Observer, Options},
    },
};
use magician_engine::Phase;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    time::Instant,
};

fn extract(r: round4::Record, model: &Observer, options: Options, out: &mut Vec<u8>) {
    assert_eq!(r.styles.len(), 4);
    let key = r.seed.wrapping_mul(0xd134_2543_de82_ef95);
    let me = (key >> 62) as usize;
    let mut memory = Memory::default();
    let mut belief: Option<Belief> = None;
    r.replay(|g, _, _| {
        let o = g.observe(Some(me));
        if let Some(b) = &mut belief {
            memory.observe(b, &o, model, options).unwrap();
        } else {
            belief = Some(Belief::new(&o).unwrap());
            memory.init(&o);
        }
        let b = belief.as_ref().unwrap();
        if g.phase != Phase::Playing
            || g.turn != me
            || b.hypotheses.len() < 2
            || memory.history.seats[me].signals.iter().all(|&n| n == 0)
        {
            return;
        }
        assert_eq!(b.resets, 0);
        let x = calibration::features(&o, b, &memory);
        out.extend(x.map(|v| (v * 255.).round() as u8));
        if options.timeline {
            out.extend(calibration::recent(&memory));
        }
        let negatives =
            calibration::alternatives(b, key ^ o.sequence.wrapping_mul(0x6a09_e667_f3bc_c909));
        // Only the offline label uses the actual hand.
        let hand = &g.players[me].hand;
        assert!(
            b.hypotheses
                .iter()
                .any(|h| h.hand == *hand && h.weight > 0.)
        );
        out.extend(calibration::indicators(hand));
        for item in negatives {
            out.extend(item);
        }
    });
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let model = &Observer::load(&fs::read(&args[1]).unwrap()).unwrap();
    let mut out = round4::output(&args[2]);
    let workers: usize = args[3].parse().unwrap();
    let limit: usize = args[4].parse().unwrap();
    let start = Instant::now();
    let mut count = 0;
    assert!(workers > 0 && args.len() > 5);
    let timeline = args[5] == "--timeline";
    let mut paths = &args[5 + usize::from(timeline)..];
    let mut options = Options {
        bluff: 0.25,
        timeline,
        ..Options::default()
    };
    if paths.first().is_some_and(|v| v == "--context") {
        options.bluff = 0.04;
        options.contextual = true;
        options.exposure = paths[1].parse().unwrap();
        options.power = paths[2].parse().unwrap();
        options.noise = paths[3].parse().unwrap();
        options.forget = paths[4].parse().unwrap();
        assert!((0. ..=2.).contains(&options.exposure) && options.power > 0.);
        assert!((0. ..=1.).contains(&options.noise) && (0. ..=1.).contains(&options.forget));
        paths = &paths[5..];
    }
    assert!(!paths.is_empty());
    let columns = calibration::INPUT + 48 + if timeline { calibration::EXTRA } else { 0 };
    for path in paths {
        let mut lines = BufReader::new(File::open(path).unwrap())
            .lines()
            .take(if limit == 0 { usize::MAX } else { limit });
        let mut games = 0;
        loop {
            let parts = lines
                .by_ref()
                .take(workers * 128)
                .map(Result::unwrap)
                .collect::<Vec<_>>();
            if parts.is_empty() {
                break;
            }
            games += parts.len();
            std::thread::scope(|scope| {
                let mut jobs = vec![];
                for chunk in parts.chunks(128) {
                    jobs.push(scope.spawn(move || {
                        let mut v = vec![];
                        for line in chunk {
                            extract(serde_json::from_str(line).unwrap(), model, options, &mut v);
                        }
                        v
                    }));
                }
                for job in jobs {
                    let data = job.join().unwrap();
                    assert_eq!(data.len() % columns, 0);
                    count += data.len() / columns;
                    out.write_all(&data).unwrap();
                }
            });
            eprintln!(
                "{path} {games} games, {count} decisions in {:.2}s",
                start.elapsed().as_secs_f32()
            );
        }
        if limit > 0 {
            assert_eq!(games, limit);
        }
    }
    out.flush().unwrap();
}

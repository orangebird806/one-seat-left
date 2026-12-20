//! Offline calibration only. True hands are labels for the scorekeeper, never policy inputs.
// This scorekeeper observes recorded transitions without selecting actions.
#[allow(dead_code)]
#[path = "round4/entrant.rs"]
mod entrant;
mod round4;
use magician_ai::{
    Agent, Version,
    insight::reader::{Memory, Options, Reader},
};
use magician_engine::{Game, Phase};
use serde_json::json;
use std::time::Instant;
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

#[derive(Default, Clone)]
struct Stats {
    n: u64,
    missing: u64,
    brier: f64,
    nll: f64,
    top: f64,
}

impl Stats {
    fn add(&mut self, a: &Agent, g: &Game) {
        self.score(a.belief.as_ref().unwrap(), g);
    }
    fn score(&mut self, b: &magician_ai::belief::Belief, g: &Game) {
        let truth = g.players[g.turn].hand;
        assert_eq!(b.resets, 0);
        let joint = b
            .hypotheses
            .iter()
            .find(|h| h.hand == truth)
            .map_or(0., |h| h.weight);
        self.n += 1;
        self.missing += u64::from(joint == 0.);
        self.nll -= joint.max(1e-18).ln();
        let p = b.probabilities();
        let mut top = 1;
        for s in 1..=8 {
            self.brier += (p[s] - f64::from(truth[s] > 0)).powi(2) / 8.;
            if p[s] > p[top] {
                top = s;
            }
        }
        self.top += f64::from(truth[top] > 0);
    }
    fn merge(&mut self, o: &Self) {
        self.n += o.n;
        self.missing += o.missing;
        self.brier += o.brier;
        self.nll += o.nll;
        self.top += o.top;
    }
    fn value(&self) -> serde_json::Value {
        let n = self.n as f64;
        json!({"decisions":self.n,"missing":self.missing,"nll":self.nll/n,"brier":self.brier/n,"hit":self.top/n})
    }
}

fn one(r: &round4::Record, model: &Reader, opt: Option<Options>, res: &mut [Stats; 4], old: bool) {
    let n = r.styles.len();
    let mut agents = vec![
        Agent::new(
            if old {
                Version::Champion3
            } else {
                Version::Tactician
            },
            0,
            1
        );
        n
    ];
    let mut mem = vec![Memory::default(); n];
    r.replay(|g, _, _| {
        for (i, a) in agents.iter_mut().enumerate() {
            let o = g.observe(Some(i));
            if let Some(cfg) = opt {
                if let Some(b) = &mut a.belief {
                    mem[i].observe(b, &o, model, &cfg);
                } else {
                    mem[i].init(&o);
                }
            }
            a.observe(&o).unwrap();
        }
        if g.phase == Phase::Playing && g.cast_count == 0 {
            res[n - 2].add(&agents[g.turn], g);
        }
    });
}

/// Score at the start of every turn using the same histories paired across
/// all models. Keep the true hand in the scorekeeper outside the policy.
fn compare(args: &[String]) {
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let records = BufReader::new(File::open(&args[2]).unwrap())
        .lines()
        .take(games)
        .map(|s| serde_json::from_str::<round4::Record>(&s.unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(records.len(), games);
    let n = records[0].styles.len();
    assert!(records.iter().all(|r| r.styles.len() == n));
    for name in &args[5..] {
        let entry = entrant::Entry::new(name, n);
        let mut overall = Stats::default();
        let mut scores = vec![];
        let now = Instant::now();
        std::thread::scope(|s| {
            let mut jobs = vec![];
            for chunk in records.chunks(records.len().div_ceil(workers)) {
                let config = &entry;
                jobs.push(s.spawn(move || {
                    chunk
                        .iter()
                        .map(|r| {
                            let mut bots: Vec<_> =
                                (0..n).map(|i| config.spawn((i + 1) as u64)).collect();
                            let mut result = Stats::default();
                            r.replay(|g, _, _| {
                                for (i, a) in bots.iter_mut().enumerate() {
                                    a.observe(&g.observe(Some(i)));
                                }
                                if g.phase == Phase::Playing && g.cast_count == 0 {
                                    let bot = &bots[g.turn];
                                    let posterior = bot.decision_belief(&g.observe(Some(g.turn)));
                                    result.score(
                                        posterior
                                            .as_ref()
                                            .unwrap_or_else(|| bot.agent.belief.as_ref().unwrap()),
                                        g,
                                    );
                                }
                            });
                            result
                        })
                        .collect::<Vec<_>>()
                }));
            }
            for job in jobs {
                for row in job.join().unwrap() {
                    overall.merge(&row);
                    scores.push([row.n as f64, row.nll, row.brier, row.top]);
                }
            }
        });
        assert_eq!(overall.missing, 0);
        println!(
            "{}",
            json!({"model":name,"games":games,"summary":overall.value(),
            "seconds":now.elapsed().as_secs_f32(),"by_deal":scores})
        );
    }
}

/// How long does it take to distinguish a reader from a player who rarely
/// interprets calls? The scorekeeper buckets predictions *after* inference,
/// by the actual generation and how many casts were publicly observable.
fn recognize(args: &[String]) {
    use std::collections::BTreeMap;
    let limit: usize = args[3].parse().unwrap();
    let config = entrant::Entry::new(&args[4], 4);
    let mut table = BTreeMap::<(u8, usize), [f64; 7]>::new();
    let mut games = 0;
    for line in BufReader::new(File::open(&args[2]).unwrap())
        .lines()
        .take(limit)
    {
        let r: round4::Record = serde_json::from_str(&line.unwrap()).unwrap();
        assert_eq!(r.styles.len(), 4);
        let mut actors: Vec<_> = (1..=4).map(|i| config.spawn(i)).collect();
        let mut previous = [0usize; 4];
        r.replay(|g, _, action| {
            for (i, actor) in actors.iter_mut().enumerate() {
                actor.observe(&g.observe(Some(i)));
            }
            if g.phase == Phase::Playing && g.cast_count == 0 {
                let bot = &actors[g.turn];
                let adjusted = bot.decision_belief(&g.observe(Some(g.turn)));
                let b = adjusted
                    .as_ref()
                    .unwrap_or_else(|| bot.agent.belief.as_ref().unwrap());
                for (seat, &count) in previous.iter().enumerate() {
                    if seat == g.turn {
                        continue;
                    }
                    let mix = bot.observer.style_probabilities(b, seat);
                    let p = (mix[5] + mix[6]).clamp(0., 1.);
                    let weight = p / (p + 0.3 * (1. - p));
                    let stage = [1, 2, 4, 8, 16].partition_point(|&threshold| threshold <= count);
                    let row = table.entry((r.styles[seat], stage)).or_default();
                    let values = [
                        1.,
                        p,
                        weight,
                        mix[0],
                        mix[1],
                        f64::from(p < 0.1),
                        f64::from(p >= 0.7),
                    ];
                    for (x, v) in row.iter_mut().zip(values) {
                        *x += v;
                    }
                }
            }
            if (1..=8).contains(&action) {
                previous[g.turn] += 1;
            }
        });
        games += 1;
    }
    assert_eq!(games, limit);
    for ((style, stage), values) in table {
        println!(
            "{}",
            json!({"style":style,"min_casts":([0,1,2,4,8,16][stage]),"sums":values})
        );
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args[1] == "recognize" {
        return recognize(&args);
    }
    if args[1] == "compare" {
        return compare(&args);
    }
    let reader = Reader::load(&std::fs::read(&args[1]).unwrap()).unwrap();
    let games: usize = args[3].parse().unwrap();
    let workers: usize = args[4].parse().unwrap();
    let mut records = vec![];
    for line in BufReader::new(File::open(&args[2]).unwrap())
        .lines()
        .take(games)
    {
        records.push(serde_json::from_str::<round4::Record>(&line.unwrap()).unwrap());
    }
    let opts = [
        ("physical", None),
        ("legacy", None),
        ("reader", Some(Options::default())),
        (
            "focused",
            Some(Options {
                power: 1.,
                noise: 0.005,
                adaptation: 1.,
                ..Default::default()
            }),
        ),
        (
            "robust",
            Some(Options {
                power: 0.7,
                noise: 0.1,
                ..Default::default()
            }),
        ),
        (
            "moderate",
            Some(Options {
                power: 0.95,
                noise: 0.022,
                ..Default::default()
            }),
        ),
        (
            "strong",
            Some(Options {
                power: 1.,
                noise: 0.01,
                prior: [0.6, 0.18, 0.08, 0.1, 0.04],
                ..Default::default()
            }),
        ),
    ];
    for (label, cfg) in opts {
        let now = Instant::now();
        let mut all: [Stats; 4] = Default::default();
        std::thread::scope(|scope| {
            let mut threads = vec![];
            for chunk in records.chunks(records.len().div_ceil(workers)) {
                let model = &reader;
                threads.push(scope.spawn(move || {
                    let mut stats = Default::default();
                    for r in chunk {
                        one(r, model, cfg, &mut stats, label == "legacy");
                    }
                    stats
                }));
            }
            for t in threads {
                let stats = t.join().unwrap();
                for i in 0..4 {
                    all[i].merge(&stats[i]);
                }
            }
        });
        println!(
            "{}",
            json!({"model":label,"games":records.len(),"by_count":all.iter().map(Stats::value).collect::<Vec<_>>(),"seconds":now.elapsed().as_secs_f32()})
        );
    }
}

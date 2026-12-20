//! Audit what the next blood-moon seat infers from one opening call.
//! Use the public layout from cases/奇怪开局.png or synthetic opening deals.
//! No rooms, tokens, deck order, or actual student hand are read.
#[path = "lesson_signal/complete.rs"]
mod complete;
#[path = "lesson_signal/openings.rs"]
mod openings;
#[path = "../src/rng.rs"]
mod rng;
use magician_ai::insight::equity::{Position, Table};
use magician_ai::{
    Agent,
    belief::{Belief, Hand},
    policy::action_id,
};
use magician_engine::{Action, Game};
use rng::Rng;
use std::time::Instant;

const SHOWN: [[usize; 5]; 3] = [[3, 4, 6, 7, 8], [2, 6, 7, 8, 8], [3, 4, 6, 7, 8]];
fn position() -> Game {
    let mut g = Game::new(4, 777, 0).unwrap();
    g.record_events = false;
    g.events.clear();
    for (p, row) in g.players[1..].iter_mut().zip(SHOWN) {
        p.hand = [0; 9];
        for s in row {
            p.hand[s] += 1;
        }
    }
    // A placeholder until we choose one of the legitimate hands.
    g.players[0].hand = [0; 9];
    g.players[0].hand[5] = 5;
    g
}

fn world(b: &Belief, hand: Hand, rng: &mut Rng) -> Game {
    let mut g = position();
    let mut hidden: Vec<_> = (1..=8)
        .flat_map(|s| std::iter::repeat_n(s as u8, (b.unseen[s] - hand[s]) as usize))
        .collect();
    rng.shuffle(&mut hidden);
    assert_eq!(hidden.len(), 16);
    for x in &mut g.secret_pool {
        *x = hidden.pop();
    }
    g.deck = hidden;
    g.rng = rng.next();
    g.players[0].hand = hand;
    g
}

fn watch(a: &mut Agent, g: &Game, i: usize, ignore: bool) {
    let view = g.observe(Some(i));
    if ignore {
        // Do not remove public outcomes, the HP loss, or observable draws.
        // Omit just the hand-likelihood update, exactly like the notebook.
        let mut dist = a.belief.as_ref().unwrap().clone();
        dist.update(&view).unwrap();
        a.observe(&view).unwrap();
        a.belief = Some(dist);
    } else {
        a.observe(&view).unwrap();
    }
}

#[derive(Default)]
struct Listener {
    weight: f64,
    p: [f64; 9],
    choices: [f64; 9],
    miss: f64,
}

impl Listener {
    fn add(&mut self, g: &Game, bot: &mut Agent, w: f64) -> usize {
        let d = bot.decide(&g.observe(Some(1))).unwrap();
        let k = action_id(&d.action);
        self.weight += w;
        for j in 1..9 {
            self.p[j] += d.probabilities[j] * w;
        }
        self.choices[k] += w;
        if g.players[1].hand[k] == 0 {
            self.miss += w;
        }
        k
    }
    fn show(&self) -> serde_json::Value {
        let normalize = |v: f64| (v * 10000. / self.weight).round() / 100.;
        serde_json::json!({"weight":self.weight,"guess":self.p.map(normalize),"calls":self.choices.map(normalize),"miss":normalize(self.miss)})
    }
}

fn audit(b: &Belief, spell: u8, paired: bool) {
    let mut rng = Rng(7289);
    let (mut heard, mut silent) = (Listener::default(), Listener::default());
    let mut changed = 0.;
    let mut cases = 0;
    let mut towards_bad = 0.;
    let mut towards_good = 0.;
    for h in &b.hypotheses {
        if h.hand[spell as usize] > 0 || paired && (h.hand[3] > 0 || h.hand[5] > 0) {
            continue;
        }
        let mut g = world(b, h.hand, &mut rng);
        let mut a = Agent::for_players("expert", 4, 100);
        a.observe(&g.observe(Some(1))).unwrap();
        let mut alt = a.clone();
        let mut hp = g.players[0].hp;
        g.step(0, Action::Cast { spell }).unwrap();
        hp -= 1;
        assert_eq!(hp, g.players[0].hp);
        assert_eq!(g.turn, 1);
        watch(&mut a, &g, 1, false);
        watch(&mut alt, &g, 1, true);
        let x = heard.add(&g, &mut a, h.weight);
        let y = silent.add(&g, &mut alt, h.weight);
        if x != y {
            changed += h.weight;
            match (g.players[1].hand[x] > 0, g.players[1].hand[y] > 0) {
                (false, true) => towards_bad += h.weight,
                (true, false) => towards_good += h.weight,
                _ => {}
            }
        }
        cases += 1;
    }
    assert!((silent.weight - heard.weight).abs() < 1e-9);
    println!(
        "{}",
        serde_json::json!({"missed":spell,"both_absent":paired,"cases":cases,
        "heard":heard.show(),"silent":silent.show(),"changed":changed/heard.weight,
        "towards_bad":towards_bad/heard.weight,"towards_good":towards_good/heard.weight})
    );
}

// All branches start from the same sampled stones, future shuffle and
// dice stream. The player and the three listeners see only their own
// observations. Stop at the first round end and price the public scores
// with the existing round-start equity table.
fn round(g: Game, seed: u64, spell: u8, silent: bool, table: &Table) -> [f64; 6] {
    play(g, seed, spell, silent, table, ["expert"; 4])
}

fn play(g: Game, seed: u64, spell: u8, silent: bool, table: &Table, levels: [&str; 4]) -> [f64; 6] {
    first_round(g, seed, spell, silent, table, levels).0
}

fn first_round(
    mut g: Game,
    seed: u64,
    spell: u8,
    silent: bool,
    table: &Table,
    levels: [&str; 4],
) -> ([f64; 6], Game, Vec<Agent>) {
    assert!(!silent || levels == ["expert"; 4]);
    let mut seats: Vec<_> = levels
        .into_iter()
        .enumerate()
        .map(|(i, k)| Agent::for_players(k, 4, seed ^ ((i as u64 + 1) * 881)))
        .collect();
    let mut next_miss = 0.;
    let mut next_seen = false;
    while g.result.is_none() {
        for (i, seat) in seats.iter_mut().enumerate() {
            watch(seat, &g, i, silent && i != 0 && g.sequence == 1);
        }
        let i = g.turn;
        let a = if g.sequence == 0 {
            Action::Cast { spell }
        } else {
            seats[i].decide(&g.observe(Some(i))).unwrap().action
        };
        if i == 1 && !next_seen {
            next_seen = true;
            let k = action_id(&a);
            next_miss = f64::from(g.players[1].hand[k] == 0);
        }
        g.step(i, a).unwrap();
        assert!(g.sequence < 256);
    }
    let p = Position::new(&g.observe(Some(0)));
    let value = f64::from(table.start(4, p.score, g.turn)[0]);
    let result = g.result.as_ref().unwrap();
    (
        [
            value,
            f64::from(result.winner == Some(0)),
            f64::from(p.hp[0] == 0),
            f64::from(p.score[0]),
            next_miss,
            f64::from(next_seen),
        ],
        g,
        seats,
    )
}
fn paired(b: &Belief, count: usize, offset: u64) {
    let started = Instant::now();
    let table = Table::load(include_bytes!("../../../models/round4/round-equity.bin")).unwrap();
    let arms = [(3, false), (5, false), (6, false), (8, false), (3, true)];
    let mut tally = [[0.; 6]; 5];
    let mut diff = [0.; 5];
    let mut sq = [0.; 5];
    let mut payout = [0.; 5];
    let mut payout2 = [0.; 5];
    for j in 0..count {
        let mut rng = Rng(0xea29_7023_3001 ^ (offset + j as u64).wrapping_mul(0x5871_198c_02c1));
        let u = rng.unit();
        let mut cumulative = 0.;
        let h = b
            .hypotheses
            .iter()
            .find(|h| {
                cumulative += h.weight;
                u <= cumulative
            })
            .unwrap_or(b.hypotheses.last().unwrap());
        let g = world(b, h.hand, &mut rng);
        let seed = rng.next();
        let results = arms.map(|(s, silent)| round(g.clone(), seed, s, silent, &table));
        for i in 0..arms.len() {
            for k in 0..6 {
                tally[i][k] += results[i][k];
            }
            let d = results[0][0] - results[i][0];
            diff[i] += d;
            sq[i] += d * d;
            let gain = results[0][3] - results[i][3];
            payout[i] += gain;
            payout2[i] += gain * gain;
        }
        if (j + 1).is_power_of_two() && j >= 15 || j + 1 == count {
            let n = (j + 1) as f64;
            let stderr =
                |sum: f64, q: f64| ((q - sum * sum / n).max(0.) / n / (n - 1.).max(1.)).sqrt();
            let detail:Vec<_>=(0..arms.len()).map(|i|serde_json::json!({
                "spell":arms[i].0,"silent":arms[i].1,"equity":tally[i][0]/n,
                "round_win":tally[i][1]/n,"out":tally[i][2]/n,"points":tally[i][3]/n,"next_miss":tally[i][4]/tally[i][5].max(1.),
                "dream_minus":diff[i]/n,"se":stderr(diff[i],sq[i]),"points_minus":payout[i]/n,"points_se":stderr(payout[i],payout2[i])
            })).collect();
            println!(
                "{}",
                serde_json::json!({"n":j+1,"seconds":started.elapsed().as_secs_f64(),"rows":detail})
            );
        }
    }
}

// A separate generality check. Draw unbiased openings and select only
// by the visible count of dream stones, never by the recommendation.
fn survey(size: usize) {
    let mut count = 0;
    let mut groups = [[0usize; 6]; 2];
    for seed in 0..1_000_000 {
        let g = Game::new(4, 900_000 + seed, 0).unwrap();
        let o = g.observe(Some(0));
        let held = o.players[1..]
            .iter()
            .map(|p| p.hand.as_ref().unwrap().iter().filter(|s| **s == 3).count())
            .collect::<Vec<_>>();
        if held.iter().sum::<usize>() != 2 {
            continue;
        }
        let group = &mut groups[usize::from(held.contains(&2))];
        count += 1;
        group[0] += 1;
        let mut bot = Agent::for_players("expert", 4, 20);
        if bot.decide(&o).unwrap().action == (Action::Cast { spell: 3 }) {
            let l = bot.lesson(&o).unwrap();
            let a = l.analysis.unwrap();
            let ledger = a.signals.unwrap();
            group[1] += 1;
            group[2] += usize::from(a.initial != 3);
            group[3] += usize::from(a.initial == 3 && ledger.states[5].spell != 3);
            group[4] += usize::from(a.initial == 3 && ledger.states[3].spell != 3);
            group[5] += usize::from(
                a.initial == 3
                    && a.lines
                        .iter()
                        .max_by(|x, y| x.one_cast.total_cmp(&y.one_cast))
                        .unwrap()
                        .spell
                        != 3,
            );
        }
        if count == size {
            break;
        }
    }
    println!(
        "visible pair / one holder. Totals, chose dream, conceal, muted flip, miss-mark flip, one-cast flip: {groups:?}"
    );
}

fn main() {
    let b = Belief::new(&position().observe(Some(0))).unwrap();
    assert_eq!(b.unseen, [0, 1, 1, 1, 2, 5, 3, 4, 4]);
    assert!((b.probabilities()[3] - 5. / 21.).abs() < 1e-9);
    if let Some(count) = std::env::args().nth(1) {
        if count == "openings" || count == "matches" {
            let mut args = std::env::args().skip(2);
            let limit = args
                .next()
                .expect("number of eligible deals")
                .parse()
                .unwrap();
            let matches = count == "matches";
            let start = if matches { 7_500_000 } else { 6_000_000 };
            let seed = args.next().map_or(start, |v| v.parse().unwrap());
            openings::audit(limit, seed, matches);
            return;
        }
        if count == "survey" {
            survey(std::env::args().nth(2).unwrap().parse().unwrap());
            return;
        }
        paired(
            &b,
            count.parse().unwrap(),
            std::env::args()
                .nth(2)
                .map(|n| n.parse().unwrap())
                .unwrap_or(0),
        );
        return;
    }
    for (s, both) in [(3, false), (5, false), (6, false), (3, true), (5, true)] {
        audit(&b, s, both);
    }
}

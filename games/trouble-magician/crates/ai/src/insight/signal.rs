//! Four-player signalling search for a potentially match-ending dragon.
//!
//! A declared spell that is known to be absent normally wastes a turn. But
//! the caster sees a dragon that its holder cannot see. Compare
//! the normal continuation with the deliberate miss on identical *sampled*
//! worlds. Opponents see only their own synthetic observation in each branch.
use super::{
    equity::{Position, Table},
    history::History,
    observer::{Memory, Observer, Options},
    physical::EvidenceWeights,
    turn::{self, Limits},
    value::Evaluator,
};
use crate::{belief::Belief, features, policy, rng::Rng};
use magician_engine::{Action, Game, Observation, Phase};

pub(super) fn critical(o: &Observation, caller: usize, next: usize) -> bool {
    let n = o.players.len();
    if n != 4 || (caller + 1) % n != next {
        return false;
    }
    let b = &o.players[next];
    o.minimum == 1
        && o.board[1] == 0
        && o.players[caller].hp > 3
        && b.hand_count > 0
        && b.score + b.secret_count as u32 >= 5
        && (b.hand_count == 1
            || o.players
                .iter()
                .enumerate()
                .any(|(i, p)| i != next && p.hp <= 3))
}

pub fn threatened(o: &Observation, table: &Table) -> bool {
    if o.phase != Phase::Playing
        || o.legal_actions.contains(&Action::Stop)
        || !critical(o, o.turn, (o.turn + 1) % 4)
    {
        return false;
    }
    let Some(stones) = o.players[(o.turn + 1) % 4].hand.as_ref() else {
        return false;
    };
    if !stones.contains(&1) || !o.legal_actions.contains(&Action::Cast { spell: 1 }) {
        return false;
    }
    let p = Position::new(o);
    // Discouraging a dragon is of little use if another spell wins at once.
    closes(p, table, 1, 3)
        && !stones
            .iter()
            .any(|&s| s != 1 && closes(p, table, s as usize, 1))
}

fn closes(p: Position, table: &Table, spell: usize, die: u8) -> bool {
    let q = p.hit(1, spell, die);
    let clear = q.hand[1] == 0;
    (clear || q.hp[..4].contains(&0)) && q.finish(table, 1, true, clear)[1] > 0.5
}

/// The listener cannot see whether they hold the dragon or another
/// winning spell. Score the incentive separately for each possible hand.
pub(super) struct Incentive {
    probability: f64,
    alternatives: [bool; 9],
}

impl Incentive {
    pub(super) fn new(o: &Observation) -> Self {
        let p = Position::relative(o, o.turn);
        let table = super::equity_table();
        let points: [u8; 4] = std::array::from_fn(|i| p.score[i] + p.secret[i]);
        let low = p.hp[2].min(p.hp[3]);
        // Logistic fit to two selective callers, training/round4/prior.py.
        // Evaluate only public indicators, before any damage or draw.
        let flags = [
            true,
            p.hp[0] >= 5,
            p.hp[0] == 6,
            p.hp[1] >= 3,
            p.hp[1] == 6,
            low == 3,
            low == 1,
            points[0] >= 2,
            points[0] >= 4,
            points[0] >= 5,
            points[0] >= 7,
            points[1] >= 7,
            points[2].max(points[3]) >= 5,
            p.deck >= 3,
            p.deck >= 5,
            p.deck >= 9,
        ];
        let weights = [
            -7.95010, 1.07608, 0.67343, 1.38484, 0.06444, 0.99838, -0.31022, 0.73113, 0.54407,
            0.73552, 0.09937, -0.12177, -0.84294, 0.84188, 0.10874, -0.38442,
        ];
        let logit = weights
            .into_iter()
            .zip(flags)
            .map(|(w, present)| if present { w } else { 0. })
            .sum::<f64>();
        let probability = if closes(p, table, 1, 3) {
            1. / (1. + (-logit).exp())
        } else {
            0.
        };
        let alternatives = std::array::from_fn(|s| s >= 2 && closes(p, table, s, 1));
        Self {
            probability,
            alternatives,
        }
    }

    pub(super) fn prior(&self, hand: &crate::belief::Hand, base: f64) -> f64 {
        if self.probability == 0. || (2..=8).any(|s| hand[s] > 0 && self.alternatives[s]) {
            // A player may still try to misdirect us if another winning
            // move exists. Keep nonzero support for the case.
            base * 0.35
        } else {
            base + (1. - base) * self.probability
        }
    }
}

pub struct Models<'a> {
    pub observer: &'a Observer,
    pub table: &'a Table,
    pub value: &'a dyn Evaluator,
}

struct World<'a> {
    game: Game,
    beliefs: Vec<Belief>,
    next_memory: Memory,
    history: History,
    models: &'a Models<'a>,
    caller: usize,
    next: usize,
}

struct Outcome {
    value: f64,
    answered: f64,
}

impl World<'_> {
    /// Simulate just to the end of this round. The next player's response
    /// accounts for our declarations. Later moves use physical conditioning.
    fn play(&self, s: usize, response: Response) -> Option<Outcome> {
        let mut game = self.game.clone();
        let mut beliefs = self.beliefs.clone();
        let mut memory = self.next_memory.clone();
        let mut history = self.history.clone();
        let mut action = Action::Cast { spell: s as u8 };
        let mut receiving = true;
        let mut answered = 0.;
        // Explicitly bounded even for caller-supplied nonstandard snapshots.
        for _ in 0..32 {
            let actor = game.turn;
            game.step(actor, action).ok()?;
            if game.phase == Phase::Finished {
                return Some(Outcome {
                    value: f64::from(game.winners.contains(&self.caller))
                        / game.winners.len() as f64,
                    answered,
                });
            }
            if game.phase == Phase::RoundEnd {
                let p = Position::new(&game.observe(Some(self.caller)));
                let starter = (game.turn + 4 - self.caller) % 4;
                return Some(Outcome {
                    value: f64::from(self.models.table.start(4, p.score, starter)[0]),
                    answered,
                });
            }
            let turn = game.turn;
            let obs = game.observe(Some(turn));
            history.update(&obs);
            for (i, b) in beliefs.iter_mut().enumerate() {
                let view = game.observe(Some(i));
                if receiving && i == self.next {
                    let mut opt = Options::default();
                    match response {
                        Response::Trust => {}
                        Response::Ignore => {
                            opt.power = 0.;
                            opt.forget = 0.;
                        }
                        Response::Guard => {
                            opt.bluff = 0.25;
                        }
                    }
                    memory.observe(b, &view, self.models.observer, opt).ok()?;
                } else {
                    b.update_supported(&view).ok()?;
                }
            }
            if actor == self.next {
                receiving = false;
            }
            if obs.phase == Phase::ChooseSecret || obs.legal_actions.len() == 1 {
                action = obs.legal_actions.first()?.clone();
            } else {
                let limits = Limits {
                    depth: if receiving { 4 } else { 2 },
                    threshold: 0.05,
                    reveal: 1.1,
                    cutoff: 0.08,
                    follow_reveal: false,
                };
                let d = turn::plan(
                    &obs,
                    &beliefs[turn],
                    &history,
                    self.models.table,
                    self.models.value,
                    limits,
                );
                action = features::action(d.choice)?;
            }
            if receiving && turn == self.next {
                answered = f64::from(matches!(action, Action::Cast { spell: 1 }));
            }
        }
        None
    }
}

#[derive(Clone, Copy)]
enum Response {
    Trust,
    Ignore,
    Guard,
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Comparison {
    pub guard_change: f64,
    pub trust_change: f64,
    pub influence: f64,
    pub replies: [f64; 3],
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Forecast {
    /// Simulation reports a Monte Carlo standard error. For a learned
    /// forecast this is the spread of the models, not a sampling error.
    pub learned: bool,
    pub trials: u32,
    pub ordinary: f64,
    pub persuaded: f64,
    pub defended: f64,
    pub skeptical: f64,
    pub error: f64,
    pub comparison: Option<Comparison>,
}

impl Forecast {
    pub fn expected(&self) -> f64 {
        self.persuaded * (1. - self.skeptical) + self.defended * self.skeptical
    }
    pub(super) fn learned_margin(&self) -> f64 {
        0.003 + 0.15 * self.error
    }

    /// Also shown in the notebook. A declined offer can fail more
    /// than one check even if its average gain is positive.
    pub(super) fn learned_checks(&self) -> Option<[bool; 5]> {
        let c = self.comparison?;
        Some([
            self.expected() - self.ordinary > self.learned_margin(),
            c.guard_change >= -0.10,
            c.trust_change > 0.02,
            c.influence > 0.02,
            c.replies[2] > c.replies[0] + 0.10,
        ])
    }

    pub fn advisable(&self) -> bool {
        if self.learned {
            return self
                .learned_checks()
                .is_some_and(|tests| tests.into_iter().all(|pass| pass));
        }
        let change = self.expected() - self.ordinary;
        if let Some(c) = self.comparison {
            // A listener might actually be reminded of the winning spell.
            // Require both an information effect and a benefit to us.
            return change > 0.02 + 0.75 * self.error
                && c.guard_change >= -0.045
                && c.trust_change > 0.035
                && c.influence > 0.02
                && c.replies[2] > c.replies[0] + 0.05;
        }
        change > 0.02 + 0.5 * self.error && self.defended - self.ordinary > -0.12
    }
}

/// Paired counterfactuals use identical sampled hands and dice streams for the
/// two first casts. Evaluate the feint a second time against a listener who
/// ignores it or interprets it as a possible warning. Reject high downside.
pub fn assess(
    o: &Observation,
    b: &Belief,
    memory: &Memory,
    models: &Models<'_>,
    result: &turn::Result,
) -> Option<Forecast> {
    let history = &memory.history;
    let normal = result.choice;
    if normal == 0 || normal == 1 || result.values[normal] >= 0.92 || !threatened(o, models.table) {
        return None;
    }
    let next = (o.turn + 1) % 4;
    let indifferent = memory.ignores_calls(b, next);
    if indifferent > 0.8 {
        return None;
    }
    let skeptical = indifferent + (1. - indifferent) * memory.skeptical(next);
    let mut rng = Rng(0xf3a8_77b4_aebe_9083 ^ o.sequence.wrapping_mul(0x9e37_79b9));
    let recall = !memory.trace.is_empty();
    let mut paths = Rng(0x31a4_261f_c6be_7311 ^ o.sequence.wrapping_mul(0x9e37_79b9));
    let mut cache = std::collections::BTreeMap::new();
    let n = if o.deck_count == 0 { 64 } else { 32 };
    let mut sums = [0.0; 3];
    let mut details = [0.; 6];
    let mut m2 = 0.;
    let mut count = 0;
    let mut at = 0;
    let mut cumulative = b.hypotheses[0].weight;
    for j in 0..n {
        let sample = (j as f64 + rng.unit()) / n as f64;
        while sample > cumulative && at + 1 < b.hypotheses.len() {
            at += 1;
            cumulative += b.hypotheses[at].weight;
        }
        let game = policy::from_hand(o, b, b.hypotheses[at].hand, &mut rng).ok()?;
        let mut beliefs = Vec::with_capacity(4);
        for (i, seat) in history.seats[..4].iter().enumerate() {
            if i == o.turn || (recall && i == next) {
                beliefs.push(b.clone());
                continue;
            }
            let mut prior = Belief::new(&game.observe(Some(i))).ok()?;
            EvidenceWeights::new(seat).condition(&mut prior).ok()?;
            beliefs.push(prior);
        }
        let mut next_memory = Memory::default();
        if recall {
            let scenario = memory.trace.sample(&game, &mut paths)?;
            let key = (scenario, game.players[o.turn].hand);
            let item = match cache.entry(key) {
                std::collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
                std::collections::btree_map::Entry::Vacant(slot) => {
                    let restored = memory.trace.replay(
                        &slot.key().0,
                        &game.observe(Some(next)),
                        models.observer,
                    )?;
                    slot.insert(restored)
                }
            };
            (beliefs[next], next_memory) = item.clone();
        } else {
            next_memory.history = history.clone();
            next_memory.init(&game.observe(Some(next)));
        }
        let world = World {
            game,
            beliefs,
            next_memory,
            history: history.clone(),
            models,
            caller: o.turn,
            next,
        };
        let r = indifferent / skeptical;
        let response = if ((j as f64 + 1.) * r).floor() > (j as f64 * r).floor() {
            Response::Ignore
        } else {
            Response::Guard
        };
        let Some(a) = world.play(normal, Response::Trust) else {
            continue;
        };
        let Some(d) = world.play(1, Response::Trust) else {
            continue;
        };
        let (a, d, g) = if recall {
            let Some(c) = world.play(normal, Response::Guard) else {
                continue;
            };
            let Some(g) = world.play(1, Response::Guard) else {
                continue;
            };
            let Some(i) = world.play(1, Response::Ignore) else {
                continue;
            };
            details[0] += g.value - c.value;
            details[1] += d.value - a.value;
            details[2] += d.value - i.value;
            details[3] += d.answered;
            details[4] += g.answered;
            details[5] += i.answered;
            let guard = skeptical - indifferent;
            let ordinary = (1. - guard) * a.value + guard * c.value;
            let defended = (guard * g.value + indifferent * i.value) / skeptical;
            (ordinary, d.value, defended)
        } else {
            let Some(g) = world.play(1, response) else {
                continue;
            };
            (a.value, d.value, g.value)
        };
        count += 1;
        sums[0] += a;
        sums[1] += d;
        sums[2] += g;
        m2 += (d * (1. - skeptical) + g * skeptical - a).powi(2);
    }
    if count < n * 3 / 4 {
        return None;
    }
    let m = count as f64;
    let [ordinary, persuaded, defended] = sums.map(|v| v / m);
    let difference = persuaded * (1. - skeptical) + defended * skeptical - ordinary;
    let error = ((m2 / m - difference * difference).max(0.) / (m - 1.)).sqrt();
    Some(Forecast {
        learned: false,
        trials: count,
        ordinary,
        persuaded,
        defended,
        skeptical,
        error,
        comparison: recall.then(|| Comparison {
            guard_change: details[0] / m,
            trust_change: details[1] / m,
            influence: details[2] / m,
            replies: [details[3] / m, details[4] / m, details[5] / m],
        }),
    })
}

pub fn refine(
    o: &Observation,
    b: &Belief,
    memory: &Memory,
    models: &Models<'_>,
    result: &mut turn::Result,
) -> Option<Forecast> {
    let estimate = assess(o, b, memory, models, result)?;
    consider(result, estimate);
    Some(estimate)
}

/// Make decisions only by comparing estimates on matching treatment arms.
pub fn consider(result: &mut turn::Result, estimate: Forecast) {
    if estimate.advisable() {
        let normal = result.choice;
        result.values = [f64::NEG_INFINITY; 9];
        result.visits = [0; 9];
        result.values[1] = estimate.expected();
        result.values[normal] = estimate.ordinary;
        result.visits[1] = estimate.trials;
        result.visits[normal] = estimate.trials;
        result.choice = 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position() -> Game {
        let mut g = (0..500)
            .map(|seed| Game::new(4, seed, 0).unwrap())
            .find(|g| {
                g.players[1].hand[1] > 0
                    && g.players[1].hand[2] == 0
                    && g.players[1].hand[5] == 0
                    && g.players[1].hand[6] == 0
            })
            .unwrap();
        g.players[1].score = 5;
        g.players[2].hp = 1;
        g
    }

    #[test]
    fn risky_miss_requires_a_unique_immediate_match_threat() {
        let table = super::super::equity_table();
        let g = position();
        assert!(threatened(&g.observe(Some(0)), table));
        for change in 0..6 {
            let mut v = g.observe(Some(0));
            match change {
                0 => v.players[0].hp = 3,
                1 => v.players[1].score = 4,
                2 => v.players[2].hp = 4,
                3 => v.players[1].hand.as_mut().unwrap().push(6),
                4 => v.legal_actions.push(Action::Stop),
                _ => v.players[1].hand.as_mut().unwrap().retain(|&s| s != 1),
            }
            assert!(!threatened(&v, table));
        }
        // A last dragon can also win by clearing the hand at full HP.
        let mut v = g.observe(Some(0));
        v.players[2].hp = 6;
        v.players[1].hand_count = 1;
        v.players[1].hand = Some(vec![1]);
        assert!(threatened(&v, table));
    }
}

//! Evidence for a short lesson. Only this run retains compact records of
//! the best continuation after a root move, die roll and secret reveal.
//! Inputs are the same participant observations as the ordinary policy.
mod combo;
mod confidence;
mod credit;
mod prizes;
mod questions;
mod readback;
mod revisit;
mod signals;
mod tells;
pub(crate) use questions::Readings;
pub(crate) use revisit::Previous;
pub(crate) use signals::physical as count_only;
pub(super) use tells::{Audience, Listener};
pub use tells::{Discretion, Misdirection};

use super::{awareness::Clues, equity::Table, observer::Memory, signal::Forecast, turn, value};
use crate::belief::Belief;
use magician_engine::Observation;
use serde::Serialize;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum End {
    Pass,
    Clear,
    Strike,
    Backfire,
}

pub(super) struct Future {
    pub x: [f32; value::INPUT],
    pub clues: Clues,
}

#[derive(Clone, Copy, Default)]
struct Step {
    spell: usize,
    hit: Option<bool>,
    die: u8,
    secret: usize,
    reply: Option<Follow>,
}

struct Leaf {
    // One recorded outcome per cast, including rolls on later spells.
    play: [Step; combo::MAX],
    chance: f64,
    value: f64,
    end: End,
    future: Option<Future>,
    ending: Option<super::equity::Position>,
    limits: combo::Backed,
}

#[derive(Default)]
pub(super) struct Book {
    leaves: Vec<Leaf>,
    pub reference: Option<Future>,
    pub table: Option<Table>,
    pub initial: usize,
    pub audience: Audience,
    pub feint: Option<(usize, Forecast)>,
    pub declined: Option<(usize, Forecast)>,
    pub probing: bool,
    pub mute: bool,
    pub mute_follow: bool,
    pub unmark: bool,
    #[cfg(test)]
    pub test_cap: Option<u8>,
    #[cfg(test)]
    pub test_omit: Option<usize>,
}

impl Book {
    pub fn len(&self) -> usize {
        self.leaves.len()
    }

    pub fn handoff(&mut self, chance: f64, value: f64, future: Future) {
        self.leaves.push(Leaf {
            play: [Step::default(); combo::MAX],
            chance,
            value,
            end: End::Pass,
            future: Some(future),
            ending: None,
            limits: combo::Backed::fixed(value),
        });
    }

    pub fn settle(&mut self, chance: f64, value: f64, end: End, p: super::equity::Position) {
        self.leaves.push(Leaf {
            play: [Step::default(); combo::MAX],
            chance,
            value,
            end,
            future: None,
            ending: Some(p),
            limits: combo::Backed::fixed(value),
        });
    }

    pub fn revealed(&mut self, start: usize, depth: u8, secret: usize) {
        for item in &mut self.leaves[start..] {
            item.play[usize::from(depth)].secret = secret;
        }
    }

    pub fn line(&mut self, start: usize, depth: u8, spell: usize, hit: Option<bool>, die: u8) {
        for item in &mut self.leaves[start..] {
            let step = &mut item.play[usize::from(depth)];
            step.spell = spell;
            step.hit = hit;
            step.die = die;
        }
    }

    /// Keep the actual maximizer at every observed chance outcome. The
    /// distribution of subsequent casts is never averaged across alternatives.
    pub fn keep_best(
        &mut self,
        start: usize,
        spans: [(usize, usize); 9],
        scores: &[f64; 9],
        depth: u8,
    ) {
        let best = (0..9)
            .max_by(|&i, &j| scores[i].total_cmp(&scores[j]))
            .unwrap();
        let (a, b) = spans[best];
        debug_assert!(a >= start && b > a);
        let depth = usize::from(depth);
        if !self.probing {
            let limits = combo::backup(&self.leaves, &spans, scores, depth);
            debug_assert!((limits.caps[combo::MAX - 1] - scores[best]).abs() < 1e-8);
            // Contrast with the next best evaluated cast. A stop is
            // recorded separately. Pruned casts are never manufactured.
            let alternative = (1..9)
                .filter(|&i| i != best && scores[i].is_finite())
                .max_by(|&i, &j| scores[i].total_cmp(&scores[j]))
                .map(|i| {
                    let (from, to) = spans[i];
                    let mut hit = 0.;
                    let mut total = 0.;
                    for item in &self.leaves[from..to] {
                        total += item.chance;
                        if item.play[depth].hit == Some(true) {
                            hit += item.chance;
                        }
                    }
                    Alternative {
                        spell: i,
                        value: scores[i],
                        probability: hit / total,
                    }
                });
            let reply = Some(Follow {
                spell: best,
                value: scores[best],
                stop: scores[0],
                alternative,
            });
            for item in &mut self.leaves[a..b] {
                item.limits = limits;
                item.play[depth - 1].reply = reply;
            }
        }
        self.leaves.truncate(b);
        self.leaves.drain(start..a);
    }
}

#[derive(Clone, Copy, Serialize, PartialEq)]
pub struct Alternative {
    pub spell: usize,
    pub value: f64,
    pub probability: f64,
}

#[derive(Clone, Copy, Serialize, PartialEq)]
pub struct Follow {
    /// Zero always means stop. Here, value and stop are conditional on
    /// both a hit and the listed die / secret face, if expanded.
    pub spell: usize,
    pub value: f64,
    pub stop: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternative: Option<Alternative>,
}

#[derive(Serialize)]
pub struct Branch {
    pub hit: Option<bool>,
    pub die: u8,
    pub secret: usize,
    pub chance: f64,
    pub value: f64,
    pub follow: Option<Follow>,
    /// An immediate end, before any subsequent choice.
    pub payout: Option<Payout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub echo: Option<credit::Echo>,
    /// Conditional outcomes of the one continuation actually selected in
    /// this plan. A hit with no payout and no follow is a search cutoff.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub next: Vec<Branch>,
}

impl Branch {
    /// The search emits outcomes in depth-first order. Each leaf has its
    /// original unconditional mass until the entire line has been recorded.
    fn record(
        items: &mut Vec<Self>,
        leaf: &Leaf,
        depth: usize,
        seat: usize,
        table: &Table,
        echo: Option<credit::Echo>,
    ) {
        let step = leaf.play[depth];
        if items.last().is_none_or(|last| {
            last.hit != step.hit || last.die != step.die || last.secret != step.secret
        }) {
            let payout = if step.reply.is_none() {
                leaf.ending.map(|p| {
                    Payout::at(
                        p,
                        table,
                        seat,
                        leaf.end != End::Backfire,
                        leaf.end == End::Clear,
                    )
                })
            } else {
                None
            };
            items.push(Self {
                hit: step.hit,
                die: step.die,
                secret: step.secret,
                chance: 0.,
                value: 0.,
                follow: step.reply,
                payout,
                echo,
                next: vec![],
            });
        }
        let current = items.last_mut().unwrap();
        debug_assert!(current.follow == step.reply);
        current.chance += leaf.chance;
        current.value += leaf.chance * leaf.value;
        if let Some(follow) = step.reply
            && follow.spell != 0
        {
            debug_assert_eq!(follow.spell, leaf.play[depth + 1].spell);
            Self::record(&mut current.next, leaf, depth + 1, seat, table, None);
        }
    }

    fn normalize(&mut self, parent_mass: f64) {
        let mass = self.chance;
        debug_assert!(mass > 0.);
        self.chance /= parent_mass;
        self.value /= mass;
        for branch in &mut self.next {
            branch.normalize(mass);
        }
        if let Some(f) = self.follow {
            debug_assert!((self.value - f.value).abs() < 1e-7);
            debug_assert_eq!(self.next.is_empty(), f.spell == 0);
        }
        if !self.next.is_empty() {
            debug_assert!((self.next.iter().map(|b| b.chance).sum::<f64>() - 1.).abs() < 1e-7);
            debug_assert!(
                (self.next.iter().map(|b| b.chance * b.value).sum::<f64>() - self.value).abs()
                    < 1e-7
            );
        }
    }
}

/// Actual seat order, shared by immediate casts and longer finishes.
/// Use the engine-compatible tie-break in both places.
#[derive(Serialize, PartialEq)]
pub struct Payout {
    pub gains: Vec<u8>,
    pub hp: Vec<u8>,
    pub winners: Vec<usize>,
}

impl Payout {
    fn immediate(o: &Observation, table: &Table, spell: usize, branch: &Branch) -> Option<Self> {
        let hit = branch.hit?;
        let mut p = super::equity::Position::new(o);
        let die = branch.die.max(1);
        if hit {
            p = p.hit(0, spell, die);
        } else {
            p.hp[0] = p.hp[0].saturating_sub(die);
        }
        let empty = p.hand[0] == 0;
        if !empty && !p.hp[..p.n].contains(&0) {
            return None;
        }
        Some(Self::at(p, table, o.turn, hit, empty))
    }

    fn at(p: super::equity::Position, table: &Table, seat: usize, hit: bool, empty: bool) -> Self {
        let (gain, hp) = p.payout(0, hit, empty);
        let mut winners = vec![];
        if (0..p.n).any(|i| p.score[i] + gain[i] >= 8) {
            let pay = p.finish(table, 0, hit, empty);
            for (i, &v) in pay.iter().take(p.n).enumerate() {
                if v > 0. {
                    winners.push((seat + i) % p.n);
                }
            }
            winners.sort_unstable();
        }
        let rotate = |row: [u8; 5]| (0..p.n).map(|i| row[(i + p.n - seat) % p.n]).collect();
        Self {
            gains: rotate(gain),
            hp: rotate(hp),
            winners,
        }
    }
}

/// What really settles during our own turn. These are chance masses,
/// not predicted terminal shares on a future board. For a shared win,
/// probability (split) and its contribution to equity (share) differ.
#[derive(Default, Serialize)]
pub struct Settlement {
    pub win: f64,
    pub split: f64,
    pub share: f64,
    pub loss: f64,
    pub another_round: f64,
}

impl Settlement {
    fn add(&mut self, leaf: &Leaf) {
        let Some(p) = leaf.ending else { return };
        let (gain, _) = p.payout(0, leaf.end != End::Backfire, leaf.end == End::Clear);
        if (0..p.n).all(|i| p.score[i] + gain[i] < 8) {
            self.another_round += leaf.chance;
        } else if leaf.value == 1. {
            self.win += leaf.chance;
        } else if leaf.value == 0. {
            self.loss += leaf.chance;
        } else {
            self.split += leaf.chance;
            self.share += leaf.chance * leaf.value;
        }
    }
}

/// Mutually exclusive results by the end of our own turn. On four-seat
/// tables we also have an event model for what happens on the next turn.
#[derive(Default, Serialize)]
pub struct Outcomes {
    pub clear: f64,
    pub strike: f64,
    pub backfire: f64,
    pub pass: f64,
    pub next: Option<credit::Next>,
    pub settlement: Settlement,
}

#[derive(Default, Serialize)]
pub struct Line {
    pub spell: usize,
    pub value: f64,
    /// Value if we never cast a second spell, with the same distribution
    /// over success, rolls and revealed secrets as the full search.
    pub one_cast: f64,
    pub limits: [f64; combo::MAX],
    /// EV if we may not use spell k from the *second* cast of this
    /// turn onward. Entry zero is unrestricted (stop is always allowed).
    pub without_follow: [f64; 9],
    pub finishes: Vec<combo::Finish>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prizes: Option<prizes::Prizes>,
    /// Signed differences from a common handoff reference.
    pub factors: credit::Factors,
    /// Actual EV minus EV with just this group restored to the handoff
    /// reference. Keep the policy, terminal outcomes and branch weights.
    pub occlusion: credit::Factors,
    pub outcomes: Outcomes,
    pub branches: Vec<Branch>,
}

impl Line {
    fn add(&mut self, leaf: &Leaf, oracle: &credit::Oracle<'_>, table: &Table, o: &Observation) {
        let seat = o.turn;
        let first = leaf.play[0];
        let Leaf {
            chance,
            value,
            end,
            future,
            ..
        } = leaf;
        combo::add(&mut self.finishes, leaf, seat, table);
        self.outcomes.settlement.add(leaf);
        prizes::Prizes::record(&mut self.prizes, leaf, table, o);
        for (sum, cap) in self.limits.iter_mut().zip(leaf.limits.caps) {
            *sum += leaf.chance * cap;
        }
        for (sum, restricted) in self.without_follow.iter_mut().zip(leaf.limits.without) {
            *sum += leaf.chance * restricted;
        }
        let weight = *chance;
        let target = match end {
            End::Pass => &mut self.outcomes.pass,
            End::Clear => &mut self.outcomes.clear,
            End::Strike => &mut self.outcomes.strike,
            End::Backfire => &mut self.outcomes.backfire,
        };
        *target += weight;
        let mut change = credit::Factors::default();
        let mut echo = None;
        if let Some(future) = future {
            if first.hit == Some(false) {
                echo = Some(oracle.missed(future, table, first.spell));
            }
            let result = oracle.evaluate(future, table);
            debug_assert!((result.value - value).abs() < 1e-6);
            change = result.factors;
            self.occlusion.add(&result.occlusion, weight);
            if let Some(next) = result.next {
                self.outcomes
                    .next
                    .get_or_insert_default()
                    .add(&next, weight);
            }
        } else {
            change.settlement = value - oracle.base;
        }
        self.factors.add(&change, weight);
        self.value += weight * value;
        self.one_cast += weight * first.reply.map_or(*value, |f| f.stop);
        Branch::record(&mut self.branches, leaf, 0, seat, table, echo);
    }
}

#[derive(Serialize)]
pub struct Analysis {
    pub initial: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revisit: Option<revisit::Revisit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<revisit::Repeat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<confidence::Confidence>,
    pub reference: f64,
    pub lines: Vec<Line>,
    pub tests: Vec<questions::Probe>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub score_resets: Vec<questions::ScoreReset>,
    pub signals: Option<signals::Signals>,
    pub discretion: Option<Discretion>,
    pub misdirection: Option<Misdirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declined: Option<Misdirection>,
}

pub(crate) fn explain(
    o: &Observation,
    b: &Belief,
    mut sources: Readings<'_>,
    memory: &Memory,
    depth: u32,
    notes: &crate::lesson::Notebook,
) -> (turn::Result, Analysis) {
    let mut book = Book::default();
    let result = super::evaluate_with::<true>(o, b, memory, depth, &mut book);
    let n = o.players.len();
    let table = book.table.as_ref().expect("recorded evaluation table");
    let oracle = credit::Oracle::new(
        book.reference.as_ref().expect("handoff reference"),
        table,
        n,
    );
    let mut lines: Vec<Line> = vec![];
    for leaf in &book.leaves {
        if lines
            .last()
            .is_none_or(|line| line.spell != leaf.play[0].spell)
        {
            let mut line = Line {
                spell: leaf.play[0].spell,
                ..Default::default()
            };
            if n == 4 {
                line.outcomes.next = Some(credit::Next::default());
            }
            lines.push(line);
        }
        lines.last_mut().unwrap().add(leaf, &oracle, table, o);
    }
    for line in &mut lines {
        line.finishes.sort_by(|a, b| b.chance.total_cmp(&a.chance));
        if let Some(row) = &mut line.prizes {
            row.finish(line.outcomes.clear + line.outcomes.strike, line.value);
        }
        debug_assert!((line.value - line.limits[4]).abs() < 1e-8);
        debug_assert!((line.value - line.without_follow[0]).abs() < 1e-8);
        debug_assert!(
            line.without_follow
                .iter()
                .all(|&v| v <= line.value + 1e-8 && v >= line.one_cast - 1e-8)
        );
        debug_assert!((line.one_cast - line.limits[0]).abs() < 1e-8);
        debug_assert!(line.limits.windows(2).all(|w| w[0] <= w[1] + 1e-8));
        debug_assert!((line.branches.iter().map(|b| b.chance).sum::<f64>() - 1.).abs() < 1e-7);
        for branch in &mut line.branches {
            branch.normalize(1.);
            debug_assert!(branch.payout == Payout::immediate(o, table, line.spell, branch));
        }
        debug_assert!((oracle.base + line.factors.total() - line.value).abs() < 1e-6);
        if book.feint.is_none() {
            debug_assert!((line.value - result.values[line.spell]).abs() < 1e-7);
        }
    }
    let initial = book.initial;
    let signals = if book.feint.is_none() {
        signals::run(o, b, memory, depth, &result, &book, sources.count)
    } else {
        None
    };
    let (repeat, revisit) = notes
        .previous
        .as_deref()
        .and_then(|prev| prev.compare(o, b, memory, depth, &book, result.choice))
        .map_or((None, None), |(r, v)| (Some(r), v));
    let comparison = |(normal, forecast)| {
        let ignore = memory.ignores_calls(b, (o.turn + 1) % 4);
        Misdirection::from_forecast(o, table, normal, forecast, ignore)
    };
    let misdirection = book.feint.and_then(comparison);
    let declined = book.declined.and_then(comparison);
    let discretion = (result.choice != initial && misdirection.is_none())
        .then(|| book.audience.explain(initial, &result, o, b, memory));
    let mut tests = if misdirection.is_none() {
        sources.count = sources.count.filter(|c| signals::differs(b, c));
        questions::checks(o, b, sources, memory, depth, &result, notes)
    } else {
        vec![]
    };
    let score_resets = questions::score_resets(o, b, memory, depth, &result, &tests);
    let confidence = if misdirection.is_none() && lines.len() >= 2 {
        confidence::sample(o, b, memory, depth, &result, &tests, repeat.as_ref())
    } else {
        None
    };
    if let Some(ledger) = &signals {
        questions::signal_tests(&mut tests, ledger);
    }
    (
        result,
        Analysis {
            initial,
            revisit,
            repeat,
            confidence,
            reference: oracle.base,
            lines,
            tests,
            score_resets,
            signals,
            discretion,
            misdirection,
            declined,
        },
    )
}

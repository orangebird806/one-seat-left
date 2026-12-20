//! Expectimax through a legal, non-decreasing sequence of casts. A branch
//! conditions the entire hand distribution, never a single sampled true hand.
//! At handoff the network estimates the continuation under normal play.
use super::{
    History,
    awareness::Clues,
    equity::{Position, Table},
    value::{Context, Evaluator, Marginals},
};
use crate::belief::{Belief, Hand, Hypothesis, choose};
use magician_engine::{Action, Observation};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub depth: u8,
    pub threshold: f64,
    pub reveal: f64,
    pub cutoff: f64,
    /// Once a secret is enumerated, give every possible face at least
    /// one chance to continue casting before applying the path cutoff.
    pub follow_reveal: bool,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 5,
            threshold: 0.025,
            reveal: 0.3,
            cutoff: 0.07,
            follow_reveal: false,
        }
    }
}

pub struct Result {
    pub choice: usize,
    pub values: [f64; 9],
    pub visits: [u32; 9],
}

impl Result {
    /// A single mapping is used for play and for the annotated lesson.
    pub(crate) fn legal(
        &self,
        o: &Observation,
    ) -> std::result::Result<(Action, Vec<crate::Estimate>), String> {
        let estimates: Vec<_> = o
            .legal_actions
            .iter()
            .filter_map(|action| {
                let id = crate::policy::action_id(action);
                let value = self.values[id];
                value.is_finite().then(|| crate::Estimate {
                    action: action.clone(),
                    value,
                    visits: self.visits[id],
                })
            })
            .collect();
        let action = estimates
            .iter()
            .find(|e| crate::policy::action_id(&e.action) == self.choice)
            .ok_or("No feasible legal action")?
            .action
            .clone();
        Ok((action, estimates))
    }
}

/// At one HP an intentional miss ends this round immediately. All surviving
/// rivals get one point plus secrets. When none of them can finish the
/// match this can deny a three-point clearing bonus. A miss must be certain
/// for every physically possible hand, however unlikely.
pub fn backfire(o: &Observation, b: &Belief, table: &Table) -> Option<(usize, f64)> {
    if o.players.len() != 4
        || o.players[b.seat].hp != 1
        || o.turn != b.seat
        || o.phase != magician_engine::Phase::Playing
        || b.hypotheses.is_empty()
    {
        return None;
    }
    let mut p = Position::new(o);
    p.hp[0] = 0;
    let value = f64::from(p.finish(table, 0, false, false)[0]);
    if value <= 0. {
        return None;
    }
    let spell = (o.minimum as usize..=8).rev().find(|&s| {
        b.hypotheses.iter().all(|h| h.hand[s] == 0)
            && o.legal_actions.contains(&Action::Cast { spell: s as u8 })
    })?;
    Some((spell, value))
}

use super::teaching::{Book, End, Future};

struct Search<'a, const RECORD: bool> {
    book: &'a mut Book,
    context: Context,
    table: &'a Table,
    value: &'a dyn Evaluator,
    limits: Limits,
    leaves: u32,
    visits: [u32; 9],
}

#[derive(Clone, Copy)]
struct Node<'a> {
    board: Position,
    clues: Clues,
    unknown: Hand,
    hands: &'a [Hypothesis],
    mass: f64,
    minimum: usize,
    depth: u8,
    path_prob: f64,
}

impl Node<'_> {
    fn moments(&self) -> Marginals {
        let mut m = Marginals::default();
        let inv = 1. / self.mass;
        for h in self.hands {
            let w = (h.weight * inv) as f32;
            for s in 1..=8 {
                if h.hand[s] > 0 {
                    m.prob[s] += w;
                    m.mean[s] += h.hand[s] as f32 * w;
                }
            }
        }
        m
    }
}

/// The outside bag includes the deck and all unknown secrets. Conditional on
/// absence, all copies of a spell are outside, so its post-draw miss probability
/// is available without enumerating every refill of the hand.
pub fn refill(p: &mut Position, u: Hand, m: &mut Marginals) {
    let k = p.deck.min(5 - p.hand[0]);
    if k == 0 {
        return;
    }
    let outside = u.iter().sum::<u8>() - p.hand[0];
    let take = k as f32 / outside as f32;
    let denom = choose(outside, k);
    for s in 1..=8 {
        let absent = (choose(outside.saturating_sub(u[s]), k) / denom) as f32;
        m.prob[s] = 1. - (1. - m.prob[s]) * absent;
        m.mean[s] += take * (u[s] as f32 - m.mean[s]);
    }
    p.deck -= k;
    p.hand[0] += k;
}

impl<const RECORD: bool> Search<'_, RECORD> {
    #[inline]
    fn cast_clues(&self, node: &Node<'_>, spell: usize, hit: bool) -> Clues {
        let updated = node.clues.cast(spell, hit);
        if RECORD && node.depth == 0 {
            updated.probe(node.clues, self.book.mute, self.book.unmark)
        } else if RECORD && self.book.mute_follow {
            updated.probe(node.clues, true, false)
        } else {
            updated
        }
    }

    #[inline]
    fn mark(&self) -> usize {
        if RECORD { self.book.len() } else { 0 }
    }

    fn settle(&mut self, p: Position, chance: f64, outcome: End) -> f64 {
        let value = f64::from(
            p.finish(
                self.table,
                0,
                outcome != End::Backfire,
                outcome == End::Clear,
            )[0],
        );
        if RECORD {
            self.book.settle(chance, value, outcome, p);
        }
        value
    }

    fn handoff(
        &mut self,
        mut p: Position,
        u: Hand,
        mut m: Marginals,
        clues: Clues,
        chance: f64,
    ) -> f64 {
        self.leaves += 1;
        if p.hp[0] == 0 {
            return self.settle(p, chance, End::Backfire);
        }
        refill(&mut p, u, &mut m);
        let x = self.context.encode(p, u, m, self.table);
        let value = self.value.share(&x, p.n, self.table, &clues);
        if RECORD {
            self.book.handoff(chance, value, Future { x, clues });
        }
        value
    }

    fn after_hit(&mut self, next: Node<'_>, reveal: bool) -> f64 {
        let p = next.board;
        if p.hand[0] == 0 || p.hp[1..p.n].contains(&0) {
            self.leaves += 1;
            let outcome = if p.hand[0] == 0 {
                End::Clear
            } else {
                End::Strike
            };
            return self.settle(p, next.path_prob, outcome);
        }
        // Explicitly average the unknown face before optimizing the subsequent
        // action. Deeper low-mass branches defer that information until replanning.
        if reveal && next.path_prob >= self.limits.reveal && next.depth < self.limits.depth {
            let outside = next.unknown.iter().sum::<u8>() - p.hand[0];
            let mut result = 0.;
            let mut revealed = Vec::with_capacity(next.hands.len());
            for s in 1..=8 {
                if next.unknown[s] == 0 {
                    continue;
                }
                revealed.clear();
                let mut mass = 0.;
                for h in next.hands {
                    let count = next.unknown[s] - h.hand[s];
                    if count == 0 {
                        continue;
                    }
                    let weight = h.weight * f64::from(count) / f64::from(outside);
                    mass += weight;
                    revealed.push(Hypothesis {
                        hand: h.hand,
                        weight,
                    });
                }
                if mass == 0. {
                    continue;
                }
                let mut u = next.unknown;
                u[s] -= 1;
                let chance = mass / next.mass;
                let mut clues = next.clues;
                clues.reveal(s);
                let child = Node {
                    unknown: u,
                    hands: &revealed,
                    mass,
                    clues,
                    path_prob: next.path_prob * chance,
                    ..next
                };
                // Omitting the choice to cast on the rarer faces used to
                // penalize taking a secret even when the owl was very likely.
                // The full branch mass still governs all deeper choices.
                let mark = self.mark();
                result += chance * self.continue_turn(child, self.limits.follow_reveal);
                if RECORD && !self.book.probing {
                    self.book.revealed(mark, next.depth - 1, s);
                }
            }
            result
        } else {
            self.continue_turn(next, false)
        }
    }

    fn continue_turn(&mut self, node: Node<'_>, after_reveal: bool) -> f64 {
        // A test can force an early stop *after* revealing the owl face.
        // Altering the search depth itself would also suppress that reveal.
        #[cfg(test)]
        if RECORD && self.book.test_cap == Some(node.depth) {
            return self.handoff(
                node.board,
                node.unknown,
                node.moments(),
                node.clues,
                node.path_prob,
            );
        }
        if (!after_reveal && node.path_prob < self.limits.threshold)
            || node.depth >= self.limits.depth
        {
            return self.handoff(
                node.board,
                node.unknown,
                node.moments(),
                node.clues,
                node.path_prob,
            );
        }
        let scores = self.visit(node, true);
        scores.into_iter().fold(f64::NEG_INFINITY, f64::max)
    }

    fn visit(&mut self, node: Node<'_>, can_stop: bool) -> [f64; 9] {
        let mut values = [f64::NEG_INFINITY; 9];
        let p = node.board;
        let moments = node.moments();
        let node_start = self.mark();
        let mut spans = [(0, 0); 9];
        if can_stop {
            values[0] = self.handoff(p, node.unknown, moments, node.clues, node.path_prob);
            if RECORD {
                spans[0] = (node_start, self.mark());
                if node.depth == 0 {
                    self.book.line(node_start, 0, 0, None, 0);
                }
            }
        }
        if node.depth == 0 {
            self.visits[0] = u32::from(can_stop);
        }
        let mut hits = Vec::with_capacity(node.hands.len());
        for s in node.minimum..=8 {
            #[cfg(test)]
            if RECORD && node.depth > 0 && self.book.test_omit == Some(s) {
                continue;
            }
            let before = self.leaves;
            let approx = moments.prob[s] as f64;
            if node.depth > 0 && approx < self.limits.cutoff && p.hand[0] > 1 {
                continue;
            }
            let mut mass = 0.;
            let mut miss = 0.;
            let mut prob = [0.; 9];
            let mut mean = [0.; 9];
            hits.clear();
            for h in node.hands {
                if h.hand[s] > 0 {
                    let mut item = h.clone();
                    item.hand[s] -= 1;
                    hits.push(item);
                    mass += h.weight;
                } else {
                    miss += h.weight;
                    for i in 1..=8 {
                        if h.hand[i] > 0 {
                            prob[i] += h.weight;
                            mean[i] += h.weight * f64::from(h.hand[i]);
                        }
                    }
                }
            }
            if mass == 0. {
                continue;
            }
            let hit_chance = mass / node.mass;
            let mut ev = 0.;
            let action_start = self.mark();
            if miss > 0. {
                let m = Marginals {
                    prob: prob.map(|v| (v / miss) as f32),
                    mean: mean.map(|v| (v / miss) as f32),
                };
                let dice = if s == 1 { 3 } else { 1 };
                for damage in 1..=dice {
                    let mut lost = p;
                    lost.hp[0] = p.hp[0].saturating_sub(damage);
                    let mark = self.mark();
                    let probability = node.path_prob * (miss / node.mass) / f64::from(dice);
                    ev += (miss / node.mass)
                        * self.handoff(
                            lost,
                            node.unknown,
                            m,
                            self.cast_clues(&node, s, false),
                            probability,
                        )
                        / f64::from(dice);
                    if RECORD && (node.depth == 0 || !self.book.probing) {
                        self.book.line(
                            mark,
                            node.depth,
                            s,
                            Some(false),
                            if dice > 1 { damage } else { 0 },
                        );
                    }
                }
            }
            let mut u = node.unknown;
            u[s] -= 1;
            let dice = if s == 1 || (s == 3 && p.hp[0] < 5) {
                3
            } else {
                1
            };
            for die in 1..=dice {
                let board = p.hit(0, s, die);
                let next = Node {
                    board,
                    clues: self.cast_clues(&node, s, true),
                    unknown: u,
                    hands: &hits,
                    mass,
                    minimum: s,
                    depth: node.depth + 1,
                    path_prob: node.path_prob * hit_chance / f64::from(dice),
                };
                let mark = self.mark();
                ev += hit_chance * self.after_hit(next, s == 4 && p.slots > 0) / f64::from(dice);
                if RECORD && (node.depth == 0 || !self.book.probing) {
                    self.book.line(
                        mark,
                        node.depth,
                        s,
                        Some(true),
                        if dice > 1 { die } else { 0 },
                    );
                }
            }
            if node.depth == 0 {
                self.visits[s] = self.leaves - before;
            } else if RECORD {
                spans[s] = (action_start, self.mark());
            }
            values[s] = ev;
        }
        if RECORD && node.depth > 0 {
            self.book.keep_best(node_start, spans, &values, node.depth);
        }
        values
    }
}

pub fn plan(
    o: &Observation,
    b: &Belief,
    h: &History,
    table: &Table,
    model: &dyn Evaluator,
    limits: Limits,
) -> Result {
    run::<false>(o, b, h, table, model, limits, &mut Book::default())
}

pub(super) fn run<const RECORD: bool>(
    o: &Observation,
    b: &Belief,
    h: &History,
    table: &Table,
    model: &dyn Evaluator,
    limits: Limits,
    book: &mut Book,
) -> Result {
    let mut search = Search::<RECORD> {
        book,
        context: Context::new(o, h, table),
        table,
        value: model,
        limits,
        leaves: 0,
        visits: [0; 9],
    };
    let node = Node {
        board: Position::new(o),
        clues: Clues::new(o, h),
        unknown: b.unseen,
        hands: &b.hypotheses,
        mass: b.hypotheses.iter().map(|e| e.weight).sum(),
        minimum: o.minimum as usize,
        depth: 0,
        path_prob: 1.,
    };
    if RECORD {
        // One common reference for every represented move. Not offered as a
        // legal choice when the player is obliged to make a first attempt.
        let mut p = node.board;
        let mut m = node.moments();
        refill(&mut p, node.unknown, &mut m);
        let x = search.context.encode(p, node.unknown, m, search.table);
        search.book.reference = Some(Future {
            x,
            clues: node.clues,
        });
    }
    let values = search.visit(node, o.legal_actions.contains(&Action::Stop));
    let choice = (0..9)
        .filter(|&i| values[i].is_finite())
        .max_by(|&a, &b| values[a].total_cmp(&values[b]))
        .unwrap_or(0);
    Result {
        choice,
        values,
        visits: search.visits,
    }
}

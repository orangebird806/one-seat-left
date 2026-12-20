//! What a point is worth on this turn's winning routes. Only edit
//! adjudicated awards, so the measured effect is not contaminated by
//! different guesses, a different survival rate, or a re-planned combo.
use super::{End, Leaf, Observation, Table};
use serde::Serialize;

#[derive(Serialize)]
pub struct Prizes {
    /// Conditional match share if we win the round on this turn.
    pub when_won: f64,
    /// Whole-line values, one independent intervention per absolute seat.
    /// For us, omit points from secrets acquired on this route. For a
    /// rival, omit that survivor's entire award. Leave other leaves intact.
    pub without: Vec<f64>,
}

impl Prizes {
    pub(super) fn record(row: &mut Option<Self>, leaf: &Leaf, table: &Table, o: &Observation) {
        if !matches!(leaf.end, End::Strike | End::Clear) {
            return;
        }
        let p = leaf.ending.expect("won round");
        let totals = row.get_or_insert_with(|| Self {
            when_won: 0.,
            without: vec![0.; p.n],
        });
        let (gains, hp) = p.payout(0, true, leaf.end == End::Clear);
        let before = o.players[o.turn].secret_count as u8;
        totals.when_won += leaf.chance * leaf.value;
        for i in 0..p.n {
            let mut changed = gains;
            changed[i] = if i == 0 { 3 + before } else { 0 };
            if changed[i] == gains[i] {
                continue;
            }
            debug_assert!(changed[i] < gains[i]);
            // Positions start at the acting seat. Whoever ended this round,
            // seat + 1 starts the next. Re-apply *both* tiebreakers if
            // multiple players still reach eight on the altered awards.
            let after = table.settle(p.n, p.score, changed, hp, 1)[0];
            totals.without[(o.turn + i) % p.n] += leaf.chance * (f64::from(after) - leaf.value);
        }
    }
    pub(super) fn finish(&mut self, chance: f64, base: f64) {
        debug_assert!(chance > 0.);
        self.when_won /= chance;
        for value in &mut self.without {
            *value += base;
            debug_assert!(*value >= -1e-7 && *value <= 1. + 1e-7);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Agent,
        insight::{
            equity::{Position, Seats},
            evaluate_with,
            teaching::Book,
        },
    };
    use magician_engine::{Action, Game, Phase};

    // Rebuild the awards from the board without using Position::payout or
    // Table::settle. A four-player table may have seat-dependent profiles.
    fn score(table: &Table, p: Position, clear: bool, exclude: usize, prior: u8) -> f64 {
        let mut scores = p.score;
        let mut gains = [0; 5];
        for i in 0..p.n {
            let paid = if i == 0 {
                3 + if exclude == 0 { prior } else { p.secret[0] }
            } else if clear || p.hp[i] == 0 || i == exclude {
                0
            } else {
                1 + p.secret[i]
            };
            scores[i] += paid;
            gains[i] = paid;
        }
        let hp: Seats = std::array::from_fn(|i| if clear && i != 0 { 0 } else { p.hp[i] });
        let rank = |i: usize| (gains[i], hp[i]);
        let winners: Vec<_> = (0..p.n).filter(|&i| scores[i] >= 8).collect();
        let Some(best) = winners.iter().map(|&i| rank(i)).max() else {
            return table.start(p.n, scores, 1)[0] as f64;
        };
        if scores[0] < 8 || rank(0) != best {
            return 0.;
        }
        1. / winners.iter().filter(|&&i| rank(i) == best).count() as f64
    }

    #[test]
    fn reprice_each_seat_against_all_terminal_boards() {
        let mut kinds = [false; 4];
        for seat in 0..4 {
            for style in 0..3 {
                let mut game = Game::new(4, 10245 + seat as u64, seat).unwrap();
                // Reach a legal last stone with an owl still possible, so
                // the lines include a hand clear and a new secret bonus.
                if style == 2 {
                    game = (1..20000)
                        .map(|seed| Game::new(4, seed, seat).unwrap())
                        .find(|g| {
                            g.players[seat].hand[4] > 0
                                && g.players[seat].hand[1..=4].iter().sum::<u8>() >= 4
                        })
                        .unwrap();
                    for _ in 0..4 {
                        let spell = (1..=4).find(|&s| game.players[seat].hand[s] > 0).unwrap();
                        game.step(seat, Action::Cast { spell: spell as u8 })
                            .unwrap();
                        if game.phase == Phase::ChooseSecret {
                            let action = game.observe(Some(seat)).legal_actions.remove(0);
                            game.step(seat, action).unwrap();
                        }
                    }
                }
                for (i, player) in game.players.iter_mut().enumerate() {
                    player.hp = 1 + ((i + seat) % 3) as u8;
                    player.score = match style {
                        0 => 0,
                        1 if i == seat => 4,
                        1 => 7,
                        _ => 6,
                    };
                }
                let mut agent = Agent::for_players("expert", 4, 0);
                let o = game.observe(Some(seat));
                agent.observe(&o).unwrap();
                let mut book = Book::default();
                evaluate_with::<true>(
                    &o,
                    agent.belief.as_ref().unwrap(),
                    agent.insight.as_deref().unwrap(),
                    agent.budget,
                    &mut book,
                );
                let table = book.table.as_ref().unwrap();
                let prior = o.players[seat].secret_count as u8;
                for s in 1..=8 {
                    let mut row = None;
                    let (mut base, mut chance, mut paid) = (0., 0., 0.);
                    let mut total = [0.; 4];
                    for leaf in book.leaves.iter().filter(|x| x.play[0].spell == s) {
                        Prizes::record(&mut row, leaf, table, &o);
                        let original = leaf.chance * leaf.value;
                        base += original;
                        if matches!(leaf.end, End::Clear | End::Strike) {
                            let p = leaf.ending.unwrap();
                            let clear = leaf.end == End::Clear;
                            kinds[usize::from(clear)] = true;
                            kinds[2] |= p.secret[0] > prior;
                            kinds[3] |= !clear
                                && p.hp[1..4].contains(&0)
                                && p.hp[1..4].iter().any(|&v| v > 0);
                            let regular = score(table, p, clear, 4, prior);
                            assert!((regular - leaf.value).abs() < 1e-7);
                            chance += leaf.chance;
                            paid += leaf.chance * regular;
                            for (i, x) in total.iter_mut().enumerate() {
                                *x +=
                                    leaf.chance * score(table, p, clear, (i + 4 - seat) % 4, prior);
                            }
                        } else {
                            total.iter_mut().for_each(|x| *x += original);
                        }
                    }
                    assert_eq!(row.is_some(), chance > 0.);
                    if let Some(mut value) = row {
                        value.finish(chance, base);
                        assert!((value.when_won - paid / chance).abs() < 1e-7);
                        for (a, b) in value.without.iter().zip(total) {
                            assert!((a - b).abs() < 1e-7);
                        }
                    }
                }
            }
        }
        assert!(kinds.into_iter().all(|k| k), "missing coverage {kinds:?}");
    }
}

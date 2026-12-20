//! Exact terminal outcomes after a cast (including forced owl resolution), from public information.
//! Override only when the alternative's worst possible payoff dominates the original's best.
use crate::{Agent, features::Features, neural::Network};
use magician_engine::{Observation, Phase};

fn finish(o: &Observation, hp: &[u8], winner: Option<usize>) -> Option<f64> {
    let me = o.viewer.unwrap();
    let gains: Vec<u32> = o
        .players
        .iter()
        .enumerate()
        .map(|(i, p)| {
            (if winner == Some(i) {
                3
            } else if hp[i] > 0 {
                1
            } else {
                0
            }) + if hp[i] > 0 { p.secret_count as u32 } else { 0 }
        })
        .collect();
    let candidates: Vec<usize> = (0..hp.len())
        .filter(|&i| o.players[i].score + gains[i] >= 8)
        .collect();
    let best = candidates.iter().map(|&i| (gains[i], hp[i])).max()?;
    let wins: Vec<usize> = candidates
        .into_iter()
        .filter(|&i| (gains[i], hp[i]) == best)
        .collect();
    Some(if wins.contains(&me) {
        1. / wins.len() as f64
    } else {
        0.
    })
}
pub(crate) fn outcome(o: &Observation, spell: usize, present: bool, die: u8) -> Option<f64> {
    let me = o.viewer.unwrap();
    let n = o.players.len();
    let mut hp: Vec<u8> = o.players.iter().map(|p| p.hp).collect();
    if !present {
        hp[me] = hp[me].saturating_sub(if spell == 1 { die } else { 1 });
        return if hp[me] == 0 {
            finish(o, &hp, None)
        } else {
            None
        };
    }
    if o.players[me].hand_count == 1 {
        // Owl resolution grants one stone before the empty-hand award, if any remain.
        let gain = 3
            + o.players[me].secret_count as u32
            + u32::from(spell == 4 && !o.secret_slots.is_empty());
        return if o.players[me].score + gain >= 8 {
            Some(1.)
        } else {
            None
        };
    }
    match spell {
        1 | 2 => {
            for (i, h) in hp.iter_mut().enumerate() {
                if i != me {
                    *h = h.saturating_sub(if spell == 1 { die } else { 1 });
                }
            }
            if spell == 2 {
                hp[me] = (hp[me] + 1).min(6);
            }
        }
        5 => {
            let down = (me + 1) % n;
            let up = (me + n - 1) % n;
            hp[down] = hp[down].saturating_sub(1);
            if up != down {
                hp[up] = hp[up].saturating_sub(1);
            }
        }
        6 => {
            let target = (me + 1) % n;
            hp[target] = hp[target].saturating_sub(1);
        }
        7 => {
            let target = (me + n - 1) % n;
            hp[target] = hp[target].saturating_sub(1);
        }
        _ => return None,
    }
    if hp.contains(&0) {
        finish(o, &hp, Some(me))
    } else {
        None
    }
}
fn bounds(o: &Observation, agent: &Agent, id: usize) -> (f64, f64) {
    if !(1..=8).contains(&id) {
        return (0., 1.);
    }
    let b = agent.belief.as_ref().unwrap();
    // Use the entire physically possible public bag, not a posterior threshold.
    // Belief normalization can discard tiny weights, which cannot certify impossibility.
    let count = o.players[b.seat].hand_count;
    let other: u8 = b.unseen.iter().sum::<u8>() - b.unseen[id];
    let mut lower: f64 = 1.;
    let mut upper: f64 = 0.;
    for present in [false, true] {
        if (present && (b.unseen[id] == 0 || count == 0)) || (!present && other < count) {
            continue;
        }
        for die in 1..=if id == 1 { 3 } else { 1 } {
            let result = outcome(o, id, present, die);
            lower = lower.min(result.unwrap_or(0.));
            upper = upper.max(result.unwrap_or(1.));
        }
    }
    (lower, upper)
}
pub fn choose(
    o: &Observation,
    agent: &Agent,
    network: &Network,
    f: &Features,
    original: usize,
) -> usize {
    if o.phase != Phase::Playing {
        return original;
    }
    let me = o.viewer.unwrap();
    if !o.players.iter().enumerate().any(|(i, p)| {
        let gain = if i == me {
            3 + u32::from(!o.secret_slots.is_empty())
        } else {
            1
        };
        p.score + gain + p.secret_count as u32 >= 8
    }) {
        return original;
    }
    let old = bounds(o, agent, original);
    if old.0 == 1. {
        return original;
    }
    let (logits, _) = network.actor_forward(f);
    let mut ids: Vec<usize> = (0..14).filter(|&i| f.mask[i] > 0).collect();
    ids.sort_by(|&a, &b| logits[b].total_cmp(&logits[a]));
    let mut choice = original;
    let mut best_lower = old.0;
    for id in ids {
        let alternative = bounds(o, agent, id);
        if alternative.0 >= old.1
            && (alternative.0 > old.0 || alternative.1 > old.1)
            && (choice == original || alternative.0 > best_lower)
        {
            choice = id;
            best_lower = alternative.0;
        }
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::{Action, Game};
    #[test]
    fn avoid_certain_backfire_but_never_treat_pruned_posterior_as_proof() {
        let mut g = Game::new(2, 917, 0).unwrap();
        g.players[0].hp = 1;
        g.players[1].score = 7;
        let o = g.observe(Some(0));
        let mut agent = crate::neural::base_agent(73);
        agent.observe(&o).unwrap();
        assert!(agent.belief.as_ref().unwrap().unseen[8] > 0);
        // Even if the approximate posterior has lost this support, physical possibility remains.
        agent
            .belief
            .as_mut()
            .unwrap()
            .hypotheses
            .retain(|h| h.hand[8] == 0);
        assert_eq!(bounds(&o, &agent, 8), (0., 1.));
        for p in &mut g.players {
            g.board[8] += p.hand[8];
            p.hand[8] = 0;
        }
        let removed = g.deck.iter().filter(|&&s| s == 8).count();
        g.deck.retain(|&s| s != 8);
        g.board[8] += removed as u8;
        for slot in &mut g.secret_pool {
            if *slot == Some(8) {
                *slot = None;
                g.board[8] += 1;
            }
        }
        assert_eq!(g.board[8], 8);
        let o = g.observe(Some(0));
        let mut agent = crate::neural::base_agent(73);
        let teacher = agent.decide(&o).unwrap();
        let f = crate::features::encode(&o, &agent, &teacher);
        let net = crate::neural::promoted_network(2).unwrap();
        assert_eq!(bounds(&o, &agent, 8), (0., 0.));
        let choice = choose(&o, &agent, &net, &f, 8);
        assert_ne!(choice, 8);
        assert!(bounds(&o, &agent, choice).1 > 0.);
        g.step(0, Action::Cast { spell: 8 }).unwrap();
        assert_eq!(g.phase, Phase::Finished);
        assert_eq!(g.winners, vec![1]);
    }
    #[test]
    fn round_gain_and_health_ties_are_not_total_score_comparisons() {
        let mut original = (0..100)
            .map(|seed| Game::new(3, seed, 0).unwrap())
            .find(|g| g.players[0].hand[5] > 0)
            .unwrap();
        for slot in 0..2 {
            original.players[1]
                .secrets
                .push(original.secret_pool[slot].take().unwrap());
        }
        original.players[0].score = 7;
        original.players[1].score = 5;
        original.players[2].score = 0;
        original.players[1].hp = 4;
        original.players[2].hp = 1;
        for (hp, payoff) in [(2, 0.), (3, 0.5), (4, 1.)] {
            let mut g = original.clone();
            g.players[0].hp = hp;
            assert_eq!(outcome(&g.observe(Some(0)), 5, true, 1), Some(payoff));
            g.step(0, Action::Cast { spell: 5 }).unwrap();
            assert_eq!(g.phase, Phase::Finished);
            let actual = if g.winners.contains(&0) {
                1. / g.winners.len() as f64
            } else {
                0.
            };
            assert_eq!(actual, payoff);
        }
    }
    #[test]
    fn last_stone_owl_includes_its_pending_bonus() {
        let mut g = (0..100)
            .map(|seed| Game::new(2, seed, 0).unwrap())
            .find(|g| g.players[0].hand[4] > 0)
            .unwrap();
        for s in 1..=8 {
            let keep = u8::from(s == 4);
            let removed = g.players[0].hand[s] - keep;
            g.players[0].hand[s] = keep;
            g.deck
                .extend(std::iter::repeat_n(s as u8, removed as usize));
        }
        g.players[0].score = 4;
        g.players[1].score = 7;
        let o = g.observe(Some(0));
        assert_eq!(outcome(&o, 4, true, 1), Some(1.));
        g.step(0, Action::Cast { spell: 4 }).unwrap();
        assert_eq!(g.phase, Phase::ChooseSecret);
        let index = g.observe(Some(0)).secret_slots[0];
        g.step(0, Action::TakeSecret { index }).unwrap();
        assert_eq!(g.phase, Phase::Finished);
        assert_eq!(g.winners, vec![0]);
    }
    #[test]
    fn public_terminal_calculation_matches_engine_including_secret_tiebreaks() {
        for n in 2..=5 {
            for seed in 0..80 {
                let mut original = Game::new(n, seed, 0).unwrap();
                for (i, p) in original.players.iter_mut().enumerate() {
                    p.score = ((seed + i as u64 * 3) % 8) as u32;
                    p.hp = ((seed + i as u64) % 6 + 1) as u8;
                }
                // Transfer real secret stones so conservation and the scoring comparison both matter.
                for slot in 0..4 {
                    if (seed + slot as u64).is_multiple_of(3) {
                        let s = original.secret_pool[slot].take().unwrap();
                        original.players[(slot + 1) % n].secrets.push(s);
                    }
                }
                for spell in 1..=8 {
                    for rng in 1..=5 {
                        let mut g = original.clone();
                        g.rng = rng;
                        let o = g.observe(Some(0));
                        let present = g.players[0].hand[spell] > 0;
                        g.step(0, Action::Cast { spell: spell as u8 }).unwrap();
                        let die = g
                            .events
                            .iter()
                            .find(|e| matches!(e.kind.as_str(), "cast" | "miscast"))
                            .and_then(|e| e.die)
                            .unwrap_or(1);
                        let expected = outcome(&o, spell, present, die);
                        let actual = if g.phase == Phase::Finished {
                            Some(if g.winners.contains(&0) {
                                1. / g.winners.len() as f64
                            } else {
                                0.
                            })
                        } else {
                            None
                        };
                        assert_eq!(
                            expected, actual,
                            "n={n}, seed={seed}, spell={spell}, die={die}"
                        );
                    }
                }
            }
        }
    }
}

//! Belief-aware heuristic expectimax over THIS turn. Deliberately not a solved full-game value.
use crate::{
    Estimate,
    belief::Belief,
    policy::{Weights, tactical_values_with},
};
use magician_engine::{Action, Observation, Phase};
pub fn plan(o: &Observation, b: &Belief, depth: u32, w: &Weights) -> Vec<Estimate> {
    let p = b.probabilities();
    let values = tactical_values_with(o, &p, w);
    let mut output = vec![];
    for (action, mut value) in values {
        if w.foresight > 0.0
            && let Action::Cast { spell } = action
        {
            let chance = p[spell as usize];
            let dice: &[u8] = if spell == 1 || spell == 3 {
                &[1, 2, 3]
            } else {
                &[1]
            };
            let success: f64 = dice
                .iter()
                .map(|&die| survival_potential(&project(o, spell, die)))
                .sum::<f64>()
                / dice.len() as f64;
            let fail_dice: &[u8] = if spell == 1 { &[1, 2, 3] } else { &[1] };
            let failure: f64 = fail_dice
                .iter()
                .map(|&damage| {
                    let mut failed = o.clone();
                    failed.players[o.turn].hp = failed.players[o.turn].hp.saturating_sub(damage);
                    survival_potential(&failed)
                })
                .sum::<f64>()
                / fail_dice.len() as f64;
            value +=
                w.foresight * (chance * success + (1.0 - chance) * failure - survival_potential(o));
        }
        if depth > 1
            && let Action::Cast { spell } = action
        {
            let chance = p[spell as usize];
            if chance > 0.0 && o.players[o.turn].hand_count > 1 {
                let mut posterior = b.clone();
                posterior.hypotheses.retain(|h| h.hand[spell as usize] > 0);
                for h in &mut posterior.hypotheses {
                    h.hand[spell as usize] -= 1;
                    h.weight /= chance;
                }
                posterior.hand_count -= 1;
                posterior.unseen[spell as usize] -= 1;
                let dice: &[u8] = if spell == 1 || spell == 3 {
                    &[1, 2, 3]
                } else {
                    &[1]
                };
                let mut future = 0.0;
                for &die in dice {
                    let next = project(o, spell, die);
                    if next.phase == Phase::Playing {
                        future += plan(&next, &posterior, depth - 1, w)
                            .iter()
                            .map(|e| e.value)
                            .fold(0.0, f64::max)
                            / dice.len() as f64;
                    }
                }
                value += chance * w.continuation * future;
            }
        }
        output.push(Estimate {
            action,
            visits: 1,
            value,
        });
    }
    output
}
/// Approximate next-cycle hazard from VISIBLE enemy cards, rather than an omniscient enemy policy.
/// Each enemy gets one probabilistic successful cast; this intentionally stops short of full-round search.
fn survival_potential(o: &Observation) -> f64 {
    let me = o.turn;
    let hp = o.players[me].hp as usize;
    if hp == 0 {
        return -4.0 - o.players[me].secret_count as f64;
    }
    if o.phase == Phase::RoundEnd {
        return 0.0;
    }
    let n = o.players.len();
    let mut damage = [0.0; 7];
    damage[0] = 1.0;
    let mut race = 0.0;
    for offset in 1..n {
        let actor = (me + offset) % n;
        let enemy = &o.players[actor];
        let cards = enemy.hand.as_deref().unwrap_or_default();
        if cards.is_empty() {
            continue;
        }
        let mut hit = [0.0; 4];
        hit[0] = 0.4;
        for &s in cards {
            let targeted = match s {
                1 | 2 => true,
                5 => (actor + 1) % n == me || (actor + n - 1) % n == me,
                6 => (actor + 1) % n == me,
                7 => (actor + n - 1) % n == me,
                _ => false,
            };
            let mass = 0.6 / cards.len() as f64;
            if !targeted {
                hit[0] += mass;
            } else if s == 1 {
                for p in hit.iter_mut().skip(1) {
                    *p += mass / 3.0;
                }
            } else {
                hit[1] += mass;
            }
        }
        let mut next = [0.0; 7];
        for d in 0..=6 {
            for (extra, p) in hit.iter().enumerate() {
                next[(d + extra).min(6)] += damage[d] * p;
            }
        }
        damage = next;
        if enemy.score + 3 + enemy.secret_count as u32 >= 8 {
            race += 0.6f64.powi(enemy.hand_count as i32);
        }
    }
    let death: f64 = damage.iter().skip(hp).sum();
    let expected: f64 = damage
        .iter()
        .enumerate()
        .map(|(d, p)| p * d.min(hp) as f64)
        .sum();
    -(3.2 + o.players[me].secret_count as f64) * death - 0.2 * expected - 0.7 * race
}
pub(crate) fn project(o: &Observation, spell: u8, die: u8) -> Observation {
    let mut v = o.clone();
    v.events.clear();
    let me = o.turn;
    let n = v.players.len();
    let left = (me + 1) % n;
    let right = (me + n - 1) % n;
    v.board[spell as usize] += 1;
    v.players[me].hand_count -= 1;
    v.minimum = spell;
    for (i, p) in v.players.iter_mut().enumerate() {
        if i == me {
            continue;
        }
        let damage = match spell {
            1 => die,
            2 => 1,
            5 if i == left || i == right => 1,
            6 if i == left => 1,
            7 if i == right => 1,
            _ => 0,
        };
        p.hp = p.hp.saturating_sub(damage);
    }
    let healing = match spell {
        2 | 8 => 1,
        3 => die,
        _ => 0,
    };
    v.players[me].hp = (v.players[me].hp + healing).min(6);
    if spell == 4 && !v.secret_slots.is_empty() {
        v.secret_slots.pop();
        v.players[me].secret_count += 1;
    }
    if v.players[me].hand_count == 0 || v.players.iter().any(|p| p.hp == 0) {
        v.phase = Phase::RoundEnd;
        v.legal_actions.clear();
    } else {
        v.legal_actions = (spell..=8).map(|spell| Action::Cast { spell }).collect();
        v.legal_actions.push(Action::Stop);
    }
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::Game;
    #[test]
    fn survival_estimate_prefers_health_against_visible_damage() {
        let mut o = Game::new(2, 1, 0).unwrap().observe(Some(0));
        o.players[1].hand = Some(vec![7; 5]);
        o.players[0].hp = 1;
        let low = survival_potential(&o);
        o.players[0].hp = 6;
        assert!(survival_potential(&o) > low);
    }
    #[test]
    fn abstract_health_and_damage_match_engine() {
        for n in 2..=5 {
            for seed in 0..30 {
                let g = Game::new(n, seed, 0).unwrap();
                for spell in [2, 5, 6, 7, 8] {
                    if g.players[0].hand[spell as usize] == 0 {
                        continue;
                    }
                    let mut real = g.clone();
                    real.players[0].hp = 3;
                    let o = real.observe(Some(0));
                    let projected = project(&o, spell, 1);
                    real.step(0, Action::Cast { spell }).unwrap();
                    assert_eq!(
                        projected.players.iter().map(|p| p.hp).collect::<Vec<_>>(),
                        real.players.iter().map(|p| p.hp).collect::<Vec<_>>()
                    );
                }
            }
        }
    }
}

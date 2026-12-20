//! Participant information for estimating the value of a deliberate miss.
//! Offline labels come from paired play on the same deal. No future
//! action, die, secret held by a rival or true own hand enters these features.
use super::{
    awareness::Clues,
    equity::{Position, Table},
    observer::Memory,
    population::Readings,
    reach,
    reader::unit,
    turn,
    value::{Context, Marginals},
};
use crate::belief::Belief;
use magician_engine::Observation;

pub const INPUT: usize = reach::INPUT + 128;

/// A known miss cannot end the round here. Use the middle damage face for
/// just the board encoding. Append terminal payoffs for every pair of dice.
pub fn features(
    o: &Observation,
    b: &Belief,
    memory: &Memory,
    table: &Table,
    plan: &turn::Result,
) -> [f32; INPUT] {
    let h = &memory.history;
    let mut p = Position::new(o);
    debug_assert_eq!(p.n, 4);
    debug_assert!(p.hp[0] > 3 && b.unseen[1] == 0);
    let next = (b.seat + 1) % 4;
    let seat = &h.seats[next];
    let mut mid = p;
    mid.hp[0] -= 2;
    let mut mine = Marginals::new(b);
    turn::refill(&mut mid, b.unseen, &mut mine);
    let clues = Clues::new(o, h).cast(1, false);
    let ctx = Context::new(o, h, table);
    let x = ctx.encode(mid, b.unseen, mine, table);
    let range = reach::Range::new(&x, table);
    let mut out = [0.; INPUT];
    out[..reach::INPUT].copy_from_slice(&range.expand(&clues.expand(&x, table)));
    let y = &mut out[reach::INPUT..];
    let hit = b.probabilities();
    let best = plan.values[plan.choice];
    for s in 1..=8 {
        let v = plan.values[s];
        y[s - 1] = f32::from(plan.choice == s);
        y[8 + s - 1] = hit[s] as f32;
        y[16 + s - 1] = v.max(0.) as f32;
        y[24 + s - 1] = if v.is_finite() {
            (1. - (best - v) * 10.) as f32
        } else {
            0.
        };
    }
    let mut mass = 0.;
    let mut entropy = 0.;
    for hand in &b.hypotheses {
        mass += hand.weight * hand.weight;
        entropy -= hand.weight * hand.weight.max(1e-300).ln();
    }
    let mix = Readings::from_memory(b, memory);
    let normal = plan.choice;
    y[32..48].copy_from_slice(&[
        best as f32,
        hit[normal] as f32,
        (b.hypotheses.len() as f32).ln() / 7.,
        entropy as f32 / 7.,
        mass as f32,
        mix.mean(),
        mix.chances()[0],
        memory.ignores_calls(b, next) as f32,
        f32::from(seat.draws) / 8.,
        f32::from(seat.turns) / 6.,
        f32::from(seat.signals[1]) / 2.,
        f32::from(seat.absent[1].min(5)) / 5.,
        f32::from(seat.hand) / f32::from(seat.hand + p.deck + 4 - p.secret[1]),
        f32::from(p.hp[0] - 3) / 3.,
        f32::from(p.hp[2].min(p.hp[3])) / 3.,
        f32::from(mid.hp[0] <= p.hp[2].min(p.hp[3])),
    ]);
    for s in 1..=8 {
        let j = 48 + 6 * (s - 1);
        y[j..j + 6].copy_from_slice(&[
            f32::from(seat.signals[s]) / 5.,
            f32::from(seat.recent[s]) / 3.,
            f32::from(seat.first[s]) / 3.,
            f32::from(seat.recent_first[s]) / 2.,
            f32::from(seat.absent[s].min(5)) / 5.,
            f32::from(seat.failed[s]) / 3.,
        ]);
    }
    let original = p.hp[0];
    for damage in 0..=3 {
        p.hp[0] = original - damage;
        let start = 96 + 8 * damage as usize;
        for die in 1..=3 {
            let q = p.hit(1, 1, die);
            let clear = q.hand[1] == 0;
            let j = start + 2 * (die - 1) as usize;
            if clear || q.hp[..4].contains(&0) {
                let shares = q.finish(table, 1, true, clear);
                y[j] = shares[0];
                y[j + 1] = shares[1];
            }
        }
        let mut failure = p;
        failure.hp[1] = 0;
        let shares = failure.finish(table, 1, false, false);
        y[start + 6] = shares[0];
        y[start + 7] = shares[1];
    }
    for v in y {
        *v = unit(*v);
    }
    out
}

pub type Model = super::four::Endgame<INPUT, 8>;

fn predictions(logits: [f32; 8], planned: f32) -> [f64; 8] {
    let p = f64::from(planned).clamp(0.01, 0.99);
    let baseline = (p / (1. - p)).ln();
    std::array::from_fn(|i| {
        let raw = f64::from(logits[i]) + if i < 5 { baseline } else { 0. };
        1. / (1. + (-raw).exp())
    })
}

/// Predict all five treatment arms on exactly the same participant view.
/// The last three outputs describe the chance of answering with #1 under
/// trust, skepticism, or a listener who ignores the declaration entirely.
pub fn assess(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    table: &Table,
    plan: &turn::Result,
    models: &[Model],
) -> Option<super::signal::Forecast> {
    use super::signal::{Comparison, Forecast, threatened};
    let normal = plan.choice;
    if normal < 2 || plan.values[normal] >= 0.92 || models.is_empty() || !threatened(o, table) {
        return None;
    }
    let next = (o.turn + 1) % 4;
    let ignore = m.ignores_calls(b, next);
    if ignore > 0.8 {
        return None;
    }
    let guard = (1. - ignore) * m.skeptical(next);
    let skeptical = guard + ignore;
    let x = features(o, b, m, table, plan);
    let n = models.len() as f64;
    let mut y = [0.; 8];
    let mut gain = 0.;
    let mut square = 0.;
    for net in models {
        let scores = predictions(net.logits(&x), x[reach::INPUT + 32]);
        let delta = (1. - skeptical) * (scores[2] - scores[0])
            + guard * (scores[3] - scores[1])
            + ignore * (scores[4] - scores[0]);
        gain += delta;
        square += delta * delta;
        for (avg, value) in y.iter_mut().zip(scores) {
            *avg += value / n;
        }
    }
    // Disagreement between independently initialized models is a heuristic
    // caution margin. Their training sets overlap, so do not divide by sqrt(n).
    let disagreement = ((square - gain * gain / n).max(0.) / (n - 1.).max(1.)).sqrt();
    Some(Forecast {
        learned: true,
        trials: models.len() as u32,
        ordinary: (1. - guard) * y[0] + guard * y[1],
        persuaded: y[2],
        defended: (guard * y[3] + ignore * y[4]) / skeptical,
        skeptical,
        error: disagreement,
        comparison: Some(Comparison {
            guard_change: y[3] - y[1],
            trust_change: y[2] - y[0],
            influence: y[2] - y[4],
            replies: [y[5], y[6], y[7]],
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn planned_log_odds_are_applied_only_to_outcome_heads() {
        let result = predictions([0.; 8], 0.25);
        assert!(result[..5].iter().all(|p| (p - 0.25).abs() < 1e-9));
        assert_eq!(&result[5..], &[0.5; 3]);
        assert!(predictions([0.; 8], 0.)[0] > 0.);
        assert!(predictions([0.; 8], 1.)[0] < 1.);
    }
}

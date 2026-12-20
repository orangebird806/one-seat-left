//! Counterfactual signaling between nearly tied moves. The speaker can
//! see the next player's hand. How much more typical is a declaration for
//! those particular stones than for the other hands the listener might
//! believe in? The likelihood ratio is a proxy for the information given
//! away, not a forecast of the effect on match results.
use super::{
    equity::Position,
    observer::{INPUT, Memory, Observer, RICH, SEQUENTIAL, View},
    physical::EvidenceWeights,
    turn::Result,
};
use crate::belief::{Belief, Hand};
use magician_engine::Observation;

fn quantile(b: &Belief, mut u: f64) -> Hand {
    for h in &b.hypotheses {
        u -= h.weight;
        if u <= 0. {
            return h.hand;
        }
    }
    b.hypotheses.last().unwrap().hand
}

pub(super) fn choice(model: &Observer, view: &View, hand: &Hand, recognized: bool) -> [f64; 9] {
    let raw = if model.extra_inputs() == SEQUENTIAL - INPUT {
        model.predict(&view.encode_sequential(hand))
    } else {
        model.predict(&view.encode_rich(hand))
    };
    // A strong observer can attribute our move to multiple styles. Use
    // the recent turn-search head with a small component for older styles.
    let mut p = [0.; 9];
    let heads = raw.as_chunks::<9>().0;
    let active = if heads.len() >= 10 { 9 } else { 6 };
    let mix = if recognized && heads.len() >= 11 {
        [(10, 0.55), (active, 0.30), (6, 0.15)]
    } else {
        [(active, 0.8), (6, 0.2), (0, 0.)]
    };
    for (id, weight) in mix {
        if weight == 0. {
            continue;
        }
        let head = &heads[id];
        let top = (0..9)
            .filter(|&i| view.legal[i])
            .map(|i| head[i])
            .fold(f32::NEG_INFINITY, f32::max);
        let q = std::array::from_fn::<_, 9, _>(|i| {
            if view.legal[i] {
                f64::from((head[i] - top).exp())
            } else {
                0.
            }
        });
        let sum = q.iter().sum::<f64>();
        for i in 0..9 {
            p[i] += weight * q[i] / sum;
        }
    }
    p
}

/// Return a bounded estimate in nats for each possible message. No actual
/// speaker hand or opponent secret faces are passed to the procedure.
pub fn information(o: &Observation, b: &Belief, m: &Memory, model: &Observer) -> Option<[f64; 9]> {
    for_listener(o, b, m, model, 1, Audience::NextReader, None)
}

/// Approximate the value of a listener's next opening against the stones
/// we can see. The listener chooses under their own estimated probabilities.
/// Soft selection avoids discontinuities at small Monte Carlo margins.
struct Opening {
    hit: [f64; 9],
    miss: [f64; 9],
}

impl Opening {
    fn new(listener: &Observation) -> Self {
        use crate::policy;
        let mut o = listener.clone();
        o.legal_actions = (1..=8)
            .map(|spell| magician_engine::Action::Cast { spell })
            .collect();
        let values = |p| {
            let mut scores = [0.; 9];
            for (action, v) in policy::tactical_values(&o, &[p; 9]) {
                scores[policy::action_id(&action)] = v;
            }
            scores
        };
        Self {
            hit: values(1.),
            miss: values(0.),
        }
    }

    fn expected(&self, p: [f64; 9], known: Hand) -> f64 {
        let score =
            std::array::from_fn::<_, 9, _>(|s| p[s] * self.hit[s] + (1. - p[s]) * self.miss[s]);
        let best = score[1..].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut sum = 0.;
        let mut reward = 0.;
        for s in 1..=8 {
            let weight = (4. * (score[s] - best)).exp();
            sum += weight;
            reward += weight
                * if known[s] != 0 {
                    self.hit[s]
                } else {
                    self.miss[s]
                };
        }
        reward / sum
    }
}

/// Freeze the speaker's public context and leave just the listener's
/// visible hand variable, for both the policy and the teaching comparison.
pub(super) fn speaker(
    o: &Observation,
    m: &Memory,
    model: &Observer,
    offset: usize,
) -> Option<(View, Hand)> {
    let actor = o.viewer?;
    let next = (actor + offset) % 4;
    let mut view = match model.extra_inputs() + INPUT {
        RICH => View::rich(o, actor, &m.history),
        SEQUENTIAL => View::sequential(o, actor, &m.history),
        _ => return None,
    };
    let mut known = [0; 9];
    for &spell in o.players[next].hand.as_ref()? {
        known[spell as usize] += 1;
        view.frame.pool[spell as usize] += 1;
    }
    let start = 176 + (offset - 1) * 8;
    view.cards = Some(start);
    view.base[start..start + 8].fill(0.);
    Some((view, known))
}

fn for_listener(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    model: &Observer,
    offset: usize,
    audience: Audience,
    note: Option<&mut super::teaching::Listener>,
) -> Option<[f64; 9]> {
    let actor = o.viewer?;
    if actor != o.turn || actor != b.seat || o.players.len() != 4 || b.hypotheses.is_empty() {
        return None;
    }
    let next = (actor + offset) % 4;
    let (view, known) = speaker(o, m, model, offset)?;
    let recognized = audience == Audience::Recognized;
    let marginal = matches!(audience, Audience::Marginal | Audience::Decision);
    let actual = choice(model, &view, &known, recognized);
    let mut possible = [0.; 9];
    let mut before = [0.; 9];
    let mut joint = [[0.; 9]; 9];
    let weights = EvidenceWeights::new(&m.history.seats[next]);
    let mut listener = o.clone();
    listener.viewer = Some(next);
    listener.players[next].hand = None;
    listener.players[actor].secrets = None;
    // Integrate the listener's unknown perspective over our own belief.
    // Stratified quantiles keep the approximation stable across replays.
    for i in 0..3 {
        let sample = quantile(b, (i as f64 + 0.5) / 3.);
        listener.players[actor].hand = Some(
            (1..=8)
                .flat_map(|s| std::iter::repeat_n(s as u8, sample[s] as usize))
                .collect(),
        );
        let mut prior = Belief::new(&listener).ok()?;
        weights.condition(&mut prior).ok()?;
        for j in 0..4 {
            let alt = quantile(&prior, ((3 * j + i) as f64 + 0.5) / 12.);
            let prob = choice(model, &view, &alt, recognized);
            for k in 0..9 {
                possible[k] += prob[k] / 12.;
            }
            if marginal {
                for s in 1..=8 {
                    if alt[s] > 0 {
                        before[s] += 1. / 12.;
                        for k in 0..9 {
                            joint[k][s] += prob[k] / 12.;
                        }
                    }
                }
            }
        }
    }
    if let Some(note) = note {
        note.seat = next;
        note.visible = actual;
        note.average = possible;
    }
    let opening = (audience == Audience::Decision).then(|| {
        let action = Opening::new(&listener);
        let value = action.expected(before, known);
        (action, value)
    });
    Some(std::array::from_fn(|i| {
        let leak = ((actual[i] + 0.005) / (possible[i] + 0.005))
            .ln()
            .clamp(-2., 2.);
        if !marginal {
            return leak;
        }
        // Apply the same smoothed likelihood to all twelve hypotheses.
        // A mark about a second copy of a spell can be less useful than
        // revealing whether the listener can kill with the first copy.
        let after =
            std::array::from_fn(|s| (joint[i][s] + 0.005 * before[s]) / (possible[i] + 0.005));
        let improvement = (1..=8)
            .map(|s| {
                let y = f64::from(known[s] > 0);
                (y - before[s]).powi(2) - (y - after[s]).powi(2)
            })
            .sum::<f64>();
        match &opening {
            Some((actions, start)) => {
                (0.50 * leak + 0.6 * improvement + 0.75 * (actions.expected(after, known) - start))
                    .clamp(-2., 2.)
            }
            None => (0.45 * leak + 1.4 * improvement).clamp(-2., 2.),
        }
    }))
}

/// A declaration can be used only if someone gets to act on it. Average
/// over our unknown hand and die, stopping at a clear, kill, or backfire.
fn survives(p: Position, hit: [f64; 9]) -> [f64; 9] {
    std::array::from_fn(|spell| {
        if spell == 0 {
            return 1.;
        }
        let faces = if spell == 1 { 3 } else { 1 };
        let mut chance = 0.;
        for die in 1..=faces {
            // The healing die cannot kill anyone or change hand size.
            let success = p.hit(0, spell, die);
            if success.hand[0] > 0 && !success.hp[..4].contains(&0) {
                chance += hit[spell];
            }
            if p.hp[0] > die {
                chance += 1. - hit[spell];
            }
        }
        (chance / f64::from(faces)).clamp(0., 1.)
    })
}

#[derive(Clone, Copy, PartialEq)]
pub enum Audience {
    NextReader,
    Readers,
    ByStakes,
    LikelyReaders,
    LikelyByStakes,
    ExpectedByStakes,
    Recognized,
    Marginal,
    Decision,
}

/// Wait for positive evidence before giving up a better move. The prior
/// alone (0.30) cannot justify it, and the effect saturates when repeated
/// choices make a strong reader likely. The middle range is continuous.
fn sensitivity(p: f64, audience: Audience) -> f64 {
    if matches!(
        audience,
        Audience::LikelyReaders
            | Audience::LikelyByStakes
            | Audience::Recognized
            | Audience::Marginal
            | Audience::Decision
    ) {
        let t = ((p - 0.35) / 0.55).clamp(0., 1.);
        t * t * (3. - 2. * t)
    } else if audience == Audience::ExpectedByStakes {
        p
    } else {
        p / (p + 0.3 * (1. - p))
    }
}

/// Each listener sees a different bag. A hint for one may mislead another.
/// Model only listeners whose play suggests they make use of such hints.
pub fn table(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    model: &Observer,
    plan: &mut Result,
    strength: f64,
    audience: Audience,
) {
    table_recorded(o, b, m, model, plan, (strength, audience), None);
}

pub(super) fn table_recorded(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    model: &Observer,
    plan: &mut Result,
    (strength, audience): (f64, Audience),
    mut record: Option<&mut super::teaching::Audience>,
) {
    let best = plan.values[plan.choice];
    if strength <= 0. || best >= 0.95 || o.players.len() != 4 {
        return;
    }
    let stakes = matches!(
        audience,
        Audience::ByStakes
            | Audience::LikelyByStakes
            | Audience::ExpectedByStakes
            | Audience::Recognized
            | Audience::Marginal
            | Audience::Decision
    )
    .then(|| {
        let p = Position::new(o);
        super::equity_table().start(4, p.score, 1)
    });
    let weights = std::array::from_fn::<_, 3, _>(|i| {
        if audience == Audience::NextReader && i > 0 {
            return 0.;
        }
        let seat = (b.seat + 1 + i) % 4;
        let mix = m.style_probabilities(b, seat);
        let p = (mix[5] + mix[6]).clamp(0., 1.);
        let sensitivity = sensitivity(p, audience);
        if sensitivity < 0.06 {
            return 0.;
        }
        if let Some(shares) = stakes {
            let mean = (1. - shares[0]).max(0.001) / 3.;
            let threat = (shares[i + 1] / mean).sqrt().clamp(0.5, 1.6);
            return sensitivity * f64::from(threat);
        }
        sensitivity
    });
    let limit = (4. * weights.iter().sum::<f64>() * strength).min(0.045);
    if !plan
        .values
        .iter()
        .enumerate()
        .any(|(k, &v)| k != plan.choice && v > best - limit)
    {
        return;
    }
    let remaining = if stakes.is_some() {
        survives(Position::new(o), b.probabilities())
    } else {
        [1.; 9]
    };
    let mut score = plan.values;
    for (i, w) in weights.into_iter().enumerate() {
        if w == 0. {
            continue;
        }
        let mut note = record.is_some().then(super::teaching::Listener::default);
        if let Some(hint) = for_listener(o, b, m, model, i + 1, audience, note.as_mut()) {
            if let (Some(book), Some(mut note)) = (record.as_deref_mut(), note) {
                note.costs = std::array::from_fn(|s| strength * w * hint[s] * remaining[s]);
                book.limit = limit;
                book.listeners.push(note);
            }
            for ((q, h), live) in score.iter_mut().zip(hint).zip(remaining) {
                *q -= strength * w * h * live;
            }
        }
    }
    for (i, &value) in plan.values.iter().enumerate() {
        if value > best - limit && score[i] > score[plan.choice] + 1e-12 {
            plan.choice = i;
        }
    }
}

pub fn refine(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    model: &Observer,
    plan: &mut Result,
    strength: f64,
) {
    plan.choice = choices(o, b, m, model, plan, [strength])[0];
}

/// Compare several leakage penalties on the same hand hypotheses and
/// exact same estimates. The original value scale remains unchanged.
pub fn choices<const N: usize>(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    model: &Observer,
    plan: &Result,
    strengths: [f64; N],
) -> [usize; N] {
    let best = plan.values[plan.choice];
    let strength = strengths.into_iter().fold(0., f64::max);
    if strength <= 0. || best >= 0.95 || o.players.len() != 4 {
        return [plan.choice; N];
    }
    let ignore = m.ignores_calls(b, (o.turn + 1) % 4);
    let scale = strength * (1. - 0.85 * ignore);
    if !plan
        .values
        .iter()
        .enumerate()
        .any(|(k, &v)| k != plan.choice && v > best - 4. * scale)
    {
        return [plan.choice; N];
    }
    let Some(signal) = information(o, b, m, model) else {
        return [plan.choice; N];
    };
    strengths.map(|penalty| {
        let scalar = penalty * (1. - 0.85 * ignore);
        let score = |i: usize| plan.values[i] - scalar * signal[i];
        let mut choice = plan.choice;
        for i in 0..9 {
            if score(i) > score(choice) + 1.0e-12 {
                choice = i;
            }
        }
        choice
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::Game;

    #[test]
    fn risk_of_ending_the_round_discounts_shared_information() {
        let view = Game::new(4, 73, 0).unwrap().observe(Some(0));
        let mut p = Position::new(&view);
        p.hp[0] = 2;
        p.hp[1] = 3;
        let live = survives(p, [0.4; 9]);
        assert_eq!(live[0], 1.);
        // Dragon hit leaves two safe faces. Miss leaves one.
        assert!((live[1] - (2. * 0.4 + 0.6) / 3.).abs() < 1e-12);
        assert_eq!(live[4], 1.);
        p.hand[0] = 1;
        p.hp[0] = 1;
        assert_eq!(survives(p, [0.4; 9])[1..], [0.; 8]);
    }

    #[test]
    fn shared_hints_respect_legal_actions_and_loss_limit() {
        for actor in 0..4 {
            let o = Game::new(4, 21, actor).unwrap().observe(Some(actor));
            let b = Belief::new(&o).unwrap();
            let mut m = Memory::default();
            m.init(&o);
            let model = super::super::opponent_model(4);
            for offset in 1..4 {
                for audience in [
                    Audience::NextReader,
                    Audience::Recognized,
                    Audience::Marginal,
                    Audience::Decision,
                ] {
                    let hint = for_listener(&o, &b, &m, model, offset, audience, None).unwrap();
                    assert!(hint.iter().all(|&v| (-2.0..=2.0).contains(&v)));
                }
            }
            let mut plan = Result {
                choice: 2,
                values: [f64::NEG_INFINITY, 0., 0.5, 0.49, 0.47, 0.4, 0.45, 0.49, 0.3],
                visits: [0; 9],
            };
            let original = plan.values;
            for audience in [
                Audience::NextReader,
                Audience::Readers,
                Audience::ByStakes,
                Audience::LikelyReaders,
                Audience::LikelyByStakes,
                Audience::ExpectedByStakes,
                Audience::Recognized,
                Audience::Marginal,
                Audience::Decision,
            ] {
                plan.choice = 2;
                table(&o, &b, &m, model, &mut plan, 0.05, audience);
                assert!(plan.values[plan.choice] > 0.5 - 0.045);
                assert_eq!(original, plan.values);
            }
        }
    }

    #[test]
    fn concealment_can_wait_for_evidence_of_a_reader() {
        let mode = Audience::LikelyReaders;
        assert_eq!(sensitivity(0.30, mode), 0.);
        assert_eq!(sensitivity(0.96, mode), 1.);
        for i in 0..100 {
            let p = f64::from(i) / 100.;
            assert!(sensitivity(p, mode) <= sensitivity(p + 0.01, mode));
            assert_eq!(
                sensitivity(p, mode),
                sensitivity(p, Audience::LikelyByStakes)
            );
            assert_eq!(sensitivity(p, Audience::ExpectedByStakes), p);
        }
    }
}

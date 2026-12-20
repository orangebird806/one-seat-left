//! Optional residual correction to the *decision-time* hand posterior.
//! Compare real hands to samples from the observer. A correction never feeds
//! back into the observer on the next step or changes physical support.
use super::{
    four::Endgame,
    observer::{self, Memory, View},
    physical::EvidenceWeights,
    population::Readings,
    reader::unit,
};
use crate::belief::{Belief, Hand};
use magician_engine::Observation;
use serde::{Deserialize, Serialize};

pub const INPUT: usize = observer::RICH + 32 + 24 * 8;
pub const LOCAL: usize = 128;
pub type Single = Endgame<LOCAL, 3>;
const EVENTS: usize = 8;
const PER_EVENT: usize = 16;
const RECENT: usize = EVENTS * PER_EVENT;
pub const EXTRA: usize = 8 * RECENT;
pub const DETAILED: usize = INPUT + EXTRA;
pub type Temporal = Endgame<{ LOCAL + RECENT }, 3>;

pub enum Model {
    Full(Box<Endgame<INPUT, 24>>),
    Shared(Box<Single>),
    Temporal(Box<Temporal>),
}

pub fn local(x: &[f32; INPUT], s: usize) -> [f32; LOCAL] {
    let mut y = [0.; LOCAL];
    y[s] = 1.;
    let mut cursor = 8;
    for (start, width) in [
        (640 + s * 24, 24),
        (48 + s * 12, 12),
        (144 + s * 4, 4),
        (320 + s * 4, 4),
        (352 + s * 4, 4),
        (384 + s * 4, 4),
        (176 + s, 1),
        (184 + s, 1),
        (192 + s, 1),
        (208 + s * 14, 14),
        (416 + s * 8, 8),
        (608, 32),
        (4, 6),
        (14, 5),
    ] {
        y[cursor..cursor + width].copy_from_slice(&x[start..start + width]);
        cursor += width;
    }
    debug_assert_eq!(cursor, LOCAL);
    y
}

impl Model {
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        if bytes.get(8..12) == Some(&(LOCAL as u32).to_le_bytes()) {
            Ok(Self::Shared(Box::new(Single::load(bytes)?)))
        } else if bytes.get(8..12) == Some(&((LOCAL + RECENT) as u32).to_le_bytes()) {
            Ok(Self::Temporal(Box::new(Temporal::load(bytes)?)))
        } else {
            Ok(Self::Full(Box::new(Endgame::load(bytes)?)))
        }
    }
    pub fn needs_timeline(&self) -> bool {
        matches!(self, Self::Temporal(_))
    }
    pub fn temporal_logits(&self, x: &[f32; INPUT], recent: &[u8; EXTRA]) -> [f32; 24] {
        let Self::Temporal(model) = self else {
            return self.logits(x);
        };
        let mut outputs = [0.; 24];
        for (s, entries) in recent.as_chunks::<RECENT>().0.iter().enumerate() {
            let mut joined = [0.; LOCAL + RECENT];
            joined[..LOCAL].copy_from_slice(&local(x, s));
            joined[LOCAL..].copy_from_slice(&entries.map(|v| f32::from(v) / 255.));
            let scores = model.logits(&joined);
            for k in 0..3 {
                outputs[k * 8 + s] = scores[k];
            }
        }
        outputs
    }
    pub fn logits(&self, x: &[f32; INPUT]) -> [f32; 24] {
        match self {
            Self::Full(model) => model.logits(x),
            Self::Temporal(_) => self.temporal_logits(x, &[0; EXTRA]),
            Self::Shared(model) => {
                let mut outputs = [0.; 24];
                for s in 0..8 {
                    let scores = model.logits(&local(x, s));
                    for k in 0..3 {
                        outputs[k * 8 + s] = scores[k];
                    }
                }
                outputs
            }
        }
    }
}

fn logodds(p: f64) -> f64 {
    ((p + 0.0001) / (1.0001 - p)).ln()
}

/// Snapshot immediately before/after the declaration likelihood. The
/// observed success and refill are dealt with separately by the physical
/// filter. Its probabilities must never enter the pre-action snapshot.
pub(super) struct Odds {
    p: [[f64; 2]; 9],
    mass: f64,
    search: f64,
}

impl Odds {
    pub fn capture(b: &Belief, search: f64) -> Self {
        let mut p = [[0.; 2]; 9];
        let mut mass = 0.;
        for h in &b.hypotheses {
            mass += h.weight;
            for (pair, &count) in p.iter_mut().zip(&h.hand).skip(1) {
                if count >= 1 {
                    pair[0] += h.weight;
                }
                if count >= 2 {
                    pair[1] += h.weight;
                }
            }
        }
        for pair in &mut p {
            *pair = pair.map(|x| (x / mass).min(1.));
        }
        Self { p, mass, search }
    }
}

/// Compact, per-round history of individual likelihood changes. A late
/// repeat of an earlier signal can convey less information than the first
/// call. Keep only entries the observing player has actually witnessed.
#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Timeline(Vec<[[u8; PER_EVENT]; 8]>);

impl Timeline {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn push(
        &mut self,
        before: Odds,
        b: &Belief,
        o: &Observation,
        first: bool,
        action: usize,
        success: bool,
    ) {
        let after = Odds::capture(b, 0.);
        let actor = &o.players[o.turn];
        let mut cards = [0u8; 9];
        for &s in actor.hand.as_deref().unwrap_or_default() {
            cards[s as usize] += 1;
        }
        let surprise = -(after.mass / before.mass).ln() / 6.;
        if self.0.len() >= EVENTS {
            self.0.remove(0);
        }
        self.0.push(std::array::from_fn(|i| {
            let s = i + 1;
            let [p, r] = before.p[s];
            let [q, u] = after.p[s];
            [
                p,
                r,
                q,
                u,
                0.5 + (logodds(q) - logodds(p)) / 12.,
                0.5 + (logodds(u) - logodds(r)) / 12.,
                surprise,
                before.search,
                ((o.turn + 4 - b.seat) % 4) as f64 / 3.,
                f64::from(cards[s]) / 4.,
                f64::from(actor.hand_count) / 5.,
                f64::from(s >= o.minimum as usize),
                f64::from(first),
                action as f64 / 8.,
                f64::from(action == s),
                f64::from(success),
            ]
            .map(|v| (v.clamp(0., 1.) * 255.).round() as u8)
        }));
    }
}

pub fn recent(memory: &Memory) -> [u8; EXTRA] {
    let mut out = [0; EXTRA];
    for (age, entry) in memory.timeline.0.iter().rev().take(EVENTS).enumerate() {
        for (s, row) in entry.iter().enumerate() {
            let k = s * RECENT + age * PER_EVENT;
            out[k..k + PER_EVENT].copy_from_slice(row);
        }
    }
    out
}

pub fn features(o: &Observation, b: &Belief, memory: &Memory) -> [f32; INPUT] {
    assert_eq!(o.players.len(), 4);
    let me = b.seat;
    let seat = &memory.history.seats[me];
    let mut x = [0.; INPUT];
    let base = View::rich(o, me, &memory.history).encode_rich(&[0; 9]);
    x[..observer::RICH].copy_from_slice(&base);
    let readings = Readings::from_memory(b, memory);
    let mut mine = [0; 9];
    for &s in o.players[me].secrets.as_deref().unwrap_or_default() {
        mine[s as usize] += 1;
    }
    let physical = EvidenceWeights::new(seat).with_counts(b.unseen);
    let mut probs = [[0.; 6]; 9];
    let mut entropy = 0.;
    let mut peak = 0f64;
    for h in &b.hypotheses {
        for (s, row) in probs.iter_mut().enumerate().skip(1) {
            row[h.hand[s] as usize] += h.weight;
        }
        entropy -= h.weight * h.weight.max(1e-300).ln();
        peak = peak.max(h.weight);
    }
    let row = &mut x[observer::RICH..];
    row[..24].copy_from_slice(&readings.0.map(|v| f32::from(v) / 255.));
    row[24..32].copy_from_slice(
        &[
            readings.mean(),
            peak as f32,
            entropy as f32 / 7.,
            (b.hypotheses.len() as f32).ln() / 7.,
            o.round as f32 / 8.,
            seat.draws as f32 / 8.,
            seat.signals.iter().copied().map(u32::from).sum::<u32>() as f32 / 24.,
            seat.recent.iter().copied().map(u32::from).sum::<u32>() as f32 / 12.,
        ]
        .map(unit),
    );
    for s in 1..=8 {
        let prior = physical.prob[s];
        let p = probs[s][1..].iter().sum::<f64>().min(1.);
        let r = probs[s][2..].iter().sum::<f64>().min(1.);
        let k = 32 + (s - 1) * 24;
        row[k..k + 24].copy_from_slice(
            &[
                p as f32,
                r as f32,
                probs[s][3..].iter().sum::<f64>() as f32,
                0.5 + logodds(p) as f32 / 20.,
                0.5 + logodds(r) as f32 / 20.,
                prior as f32,
                physical.many[s] as f32,
                0.5 + (logodds(p) - logodds(prior.min(1.))) as f32 / 12.,
                0.5 + (logodds(r) - logodds(physical.many[s].min(1.))) as f32 / 12.,
                f32::from(b.unseen[s]) / 8.,
                mine[s] as f32 / 4.,
                f32::from(mine[s] > 0),
                f32::from(seat.first[s]) / 3.,
                f32::from(seat.recent_first[s]) / 2.,
                f32::from(seat.failed[s]) / 3.,
                f32::from(seat.signals[s]) / 5.,
                f32::from(seat.recent[s]) / 3.,
                f32::from(seat.played[s]) / 3.,
                f32::from(seat.absent[s].min(5)) / 5.,
                f32::from(seat.absent[s] == 255),
                f32::from(seat.used[s].min(5)) / 5.,
                f32::from(seat.combo[s]) / 3.,
                f32::from(o.board[s]) / s as f32,
                f32::from(s >= o.minimum as usize),
            ]
            .map(unit),
        );
    }
    x
}

pub fn indicators(hand: &Hand) -> [u8; 3] {
    std::array::from_fn(|k| {
        let mut v = 0;
        for (j, &copies) in hand[1..].iter().enumerate() {
            v |= u8::from(copies as usize > k) << j;
        }
        v
    })
}

fn residuals(o: &Observation, b: &Belief, m: &Memory, model: &Model) -> Option<[f32; 24]> {
    if b.hypotheses.len() < 2 || m.history.seats[b.seat].signals.iter().all(|n| *n == 0) {
        return None;
    }
    let x = features(o, b, m);
    Some(if model.needs_timeline() {
        model.temporal_logits(&x, &recent(m))
    } else {
        model.logits(&x)
    })
}

pub fn adjust(o: &Observation, b: &Belief, m: &Memory, model: &Model, scale: f64) -> Belief {
    let Some(delta) = residuals(o, b, m, model) else {
        return b.clone();
    };
    apply(b, &delta, scale)
}

fn apply(b: &Belief, delta: &[f32; 24], scale: f64) -> Belief {
    let mut corrected = b.clone();
    let mut sum = 0.;
    for h in &mut corrected.hypotheses {
        let mut z = 0.;
        for s in 1..=8 {
            for k in 0..h.hand[s].min(3) as usize {
                z += delta[8 * k + s - 1];
            }
        }
        h.weight *= (scale * f64::from(z.clamp(-2., 2.))).exp();
        sum += h.weight;
    }
    for h in &mut corrected.hypotheses {
        h.weight /= sum;
    }
    corrected
}

/// Teaching only. Remove the three output terms for one spell (first,
/// second, third copy). Keep clipping, normalisation and the protected
/// dragon marginal identical to the real decision. Other cards may
/// still move because a hand is a joint distribution of fixed size.
pub(crate) fn probe(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    mut visit: impl FnMut(usize, &Belief),
) {
    let Some(delta) = residuals(o, b, m, super::correction()) else {
        return;
    };
    for s in 1..=8 {
        if !b.hypotheses.iter().any(|h| h.hand[s] > 0) {
            continue;
        }
        let mut reduced = delta;
        for k in 0..3 {
            reduced[8 * k + s - 1] = 0.;
        }
        let mut without = apply(b, &reduced, 1.);
        preserve_dragon(m, b, &mut without);
        visit(s, &without);
    }
}

/// The residual was fitted mainly on ordinary declarations. In a critical
/// finish the observer explicitly models the probability of a feint. Keep
/// its marginal on #1 and calibrate other stones *within* each group. This
/// also keeps the likelihood-off control free of a second, indirect update
/// to the chance of holding the dragon.
pub fn preserve_dragon(m: &Memory, original: &Belief, corrected: &mut Belief) {
    if !m.critical_miss {
        return;
    }
    let masses = |b: &Belief| {
        let mut result = [0.; 2];
        for h in &b.hypotheses {
            result[usize::from(h.hand[1] != 0)] += h.weight;
        }
        result
    };
    let raw = masses(original);
    let new = masses(corrected);
    for h in &mut corrected.hypotheses {
        let k = usize::from(h.hand[1] != 0);
        h.weight *= raw[k] / new[k];
    }
}

/// Independent offline draws for contrastive calibration. These random numbers
/// are never used for the deal, the observer or an actual decision.
pub fn alternatives(b: &Belief, key: u64) -> [[u8; 3]; 15] {
    sample_hands(b, key).map(|hand| indicators(&hand))
}

/// Draw with replacement, even when the two draws or the actual hand coincide.
/// Rejecting those draws would change the likelihood ratio being learned.
pub fn sample_hands<const N: usize>(b: &Belief, key: u64) -> [crate::belief::Hand; N] {
    let mut rng = crate::rng::Rng(key);
    std::array::from_fn(|_| b.sample(&mut rng))
}

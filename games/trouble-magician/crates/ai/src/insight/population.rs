//! Four-seat opponent adaptation. A public action can reveal both a clue
//! about our hand and something about the player who selected it. The
//! latter matters even after reshuffling: a lead is worth more against a
//! less experienced table, and high-variance continuations can be costly.
use super::{
    awareness::{self, Clues},
    equity::{Shares, Table},
    four::Endgame,
    observer::Memory,
    reach,
    reader::unit,
    value::{self, Evaluator},
};
use crate::belief::Belief;
use std::sync::Arc;

const STATES: usize = 8 * 8 * 8 * 8;
const FEATURES: usize = 32;
pub const INPUT: usize = awareness::INPUT + FEATURES;
pub type Model = Endgame<INPUT>;
pub const ADAPTIVE: usize = reach::INPUT + FEATURES;
pub type Adaptive = Endgame<ADAPTIVE, 24>;

/// Four-bit layouts are relative to the next starter. The lowest bit is
/// that player. Layout zero is never needed since we occupy one seat.
pub struct Profiles(Arc<[[f32; 4]]>);
impl Profiles {
    pub fn neutral(table: &Table) -> Self {
        let mut rows = Vec::with_capacity(15 * STATES);
        for _ in 1..16 {
            for key in 0..STATES {
                let score = std::array::from_fn(|j| ((key >> (3 * j)) & 7) as u8);
                rows.push(table.start(4, score, 0)[..4].try_into().unwrap());
            }
        }
        Self(rows.into())
    }
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != 15 * STATES * 16 {
            return Err("Invalid population table length".into());
        }
        let mut rows = Vec::with_capacity(15 * STATES);
        for v in bytes.as_chunks::<16>().0 {
            let row = v.as_chunks::<4>().0;
            let row: [f32; 4] = std::array::from_fn(|i| f32::from_le_bytes(row[i]));
            if row.iter().any(|v| !(0.0..=1.0).contains(v))
                || (row.iter().sum::<f32>() - 1.).abs() > 1e-5
            {
                return Err("Invalid population share".into());
            }
            rows.push(row);
        }
        Ok(Self(rows.into()))
    }
}

#[derive(Clone, Copy)]
pub struct Readings(pub [u8; 24]);

impl Readings {
    pub fn from_memory(b: &Belief, m: &Memory) -> Self {
        let mut readings = [0; 24];
        for (offset, dest) in readings.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let p = m.style_probabilities(b, (b.seat + 1 + offset) % 4);
            *dest = p.map(|v| (v * 255.).round() as u8);
        }
        Self(readings)
    }

    /// Head six represents turn-search players. Correct for the 20% prior
    /// used by the hand filter. The margin avoids treating any finite set
    /// of observations as proof that we know a player's policy.
    pub fn chances(self) -> [f32; 3] {
        std::array::from_fn(|i| {
            let p = f32::from(self.0[i * 8 + 6]) / 255.;
            (p / (p + 0.21 * (1. - p))).clamp(0.02, 0.99)
        })
    }

    pub fn mean(self) -> f32 {
        self.chances().iter().sum::<f32>() / 3.
    }

    fn features(self, chances: [f32; 3]) -> [f32; FEATURES] {
        let mut features = [0.; FEATURES];
        for (entry, v) in features.iter_mut().zip(self.0) {
            *entry = f32::from(v) / 255.;
        }
        features[24..27].copy_from_slice(&chances);
        features[27] = chances.iter().sum::<f32>() / 3.;
        features[28] = chances.into_iter().fold(1., f32::min);
        features[29] = chances.into_iter().fold(0., f32::max);
        features[30] = chances.iter().product();
        features[31] = chances.iter().map(|p| 1. - p).product();
        features.map(unit)
    }
}

#[derive(Clone)]
pub(super) struct Matchup {
    values: Arc<[[f32; 4]]>,
    features: [f32; FEATURES],
    weights: [f32; 8],
}

impl Matchup {
    pub(super) fn start(&self, key: usize, starter: usize) -> Shares {
        let mut result = [0.; 5];
        for (others, &mass) in self.weights.iter().enumerate() {
            if mass == 0. {
                continue;
            }
            let layout = 1 + (others << 1);
            let mask = ((layout >> starter) | (layout << (4 - starter))) & 15;
            let row = &self.values[(mask - 1) * STATES + key];
            for (i, &share) in row.iter().enumerate() {
                result[(starter + i) % 4] += mass * share;
            }
        }
        result
    }
}

impl Table {
    pub fn with_readings(&self, profiles: &Profiles, mix: Readings) -> Self {
        self.weighted(profiles, mix, mix.chances())
    }

    /// Used for offline training targets and tests with known class labels.
    /// Live search calls with_readings instead.
    pub fn weighted(&self, profiles: &Profiles, mix: Readings, chances: [f32; 3]) -> Self {
        let weights = std::array::from_fn(|mask| {
            chances
                .iter()
                .enumerate()
                .map(|(i, &p)| if mask & (1 << i) == 0 { 1. - p } else { p })
                .product()
        });
        let mut table = self.clone();
        table.field = Some(Matchup {
            values: profiles.0.clone(),
            weights,
            features: mix.features(chances),
        });
        table
    }
}

pub fn expand(x: &[f32; value::INPUT], table: &Table, c: &Clues) -> [f32; INPUT] {
    let mut features = [0.; INPUT];
    features[..awareness::INPUT].copy_from_slice(&c.expand(x, table));
    features[awareness::INPUT..].copy_from_slice(
        &table
            .field
            .as_ref()
            .expect("missing opponent readings")
            .features,
    );
    features
}

impl Evaluator for Model {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, c: &Clues) -> f64 {
        assert_eq!(n, 4);
        value::share(x, n, self.logits(&expand(x, table, c)))
    }
}

pub fn adaptive(
    x: &[f32; value::INPUT],
    table: &Table,
    c: &Clues,
    range: &reach::Range,
) -> [f32; ADAPTIVE] {
    let mut y = [0.; ADAPTIVE];
    y[..reach::INPUT].copy_from_slice(&range.expand(&c.expand(x, table)));
    y[reach::INPUT..].copy_from_slice(
        &table
            .field
            .as_ref()
            .expect("missing opponent readings")
            .features,
    );
    y
}

impl Evaluator for Adaptive {
    fn share(&self, x: &[f32; value::INPUT], n: usize, table: &Table, c: &Clues) -> f64 {
        assert_eq!(n, 4);
        let range = reach::Range::new(x, table);
        let raw = self.logits(&adaptive(x, table, c, &range));
        range.expected(&raw, value::share(x, n, raw[..5].try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditioning_rotates_both_strengths_and_starter() {
        let mut rows = vec![];
        for layout in 1usize..16 {
            for _ in 0..STATES {
                let row = std::array::from_fn(|i| {
                    if layout & (1 << i) != 0 {
                        1. / layout.count_ones() as f32
                    } else {
                        0.
                    }
                });
                rows.push(row);
            }
        }
        let profiles = Profiles(rows.into());
        let base = super::super::equity_table();
        let input = Readings([0; 24]);
        for starter in 0..4 {
            let score = [1, 2, 7, 0, 0];
            let run = |p| base.weighted(&profiles, input, p).start(4, score, starter);
            assert_eq!(run([0., 0., 1.]), [0.5, 0., 0., 0.5, 0.]);
            assert_eq!(run([0., 0.5, 0.]), [0.75, 0., 0.25, 0., 0.]);
            assert_eq!(run([1.; 3]), [0.25, 0.25, 0.25, 0.25, 0.]);
            let mut table = base.with_readings(&profiles, input);
            let test = table.start(4, score, starter);
            assert!((test.iter().sum::<f32>() - 1.).abs() < 1e-5);
            table.field = None;
            assert_eq!(
                base.start(4, score, starter),
                table.start(4, score, starter)
            );
        }
    }
}

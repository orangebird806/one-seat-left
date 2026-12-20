//! Approximate win shares at the start of a round, indexed by scores and starter.
//! Values have been computed offline by backward induction over observed round outcomes.
use magician_engine::Observation;
use std::sync::Arc;
pub type Seats = [u8; 5];
pub type Shares = [f32; 5];

#[derive(Clone)]
pub struct Table {
    values: Arc<[f32]>,
    pub(super) field: Option<super::population::Matchup>,
}

fn offset(n: usize) -> usize {
    (2..n).map(|m| m * (1 << (3 * m))).sum()
}

impl Table {
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != offset(6) * 4 {
            return Err("Invalid equity table length".into());
        }
        let values: Vec<_> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        for n in 2..=5 {
            for row in values[offset(n)..offset(n + 1)].chunks_exact(n) {
                if row.iter().any(|&v| !(0.0..=1.0).contains(&v))
                    || (row.iter().sum::<f32>() - 1.).abs() > 1e-5
                {
                    return Err("Invalid equity table row".into());
                }
            }
        }
        Ok(Self {
            values: values.into(),
            field: None,
        })
    }
    pub fn start(&self, n: usize, score: Seats, starter: usize) -> Shares {
        let mut key = 0;
        for i in 0..n {
            let s = score[(starter + i) % n];
            debug_assert!(s < 8);
            key |= (s.min(7) as usize) << (3 * i);
        }
        if n == 4
            && let Some(field) = &self.field
        {
            return field.start(key, starter);
        }
        let index = offset(n) + key * n;
        let mut values = [0.; 5];
        for i in 0..n {
            values[(starter + i) % n] = self.values[index + i];
        }
        values
    }

    /// The match tiebreak uses this round's gain, then post-spell HP.
    /// Call with zero HP for all other players on an empty-hand finish.
    pub fn settle(
        &self,
        n: usize,
        mut scores: Seats,
        gain: Seats,
        hp: Seats,
        next: usize,
    ) -> Shares {
        let mut best = None;
        for i in 0..n {
            scores[i] += gain[i];
            if scores[i] >= 8 {
                best = best.max(Some((gain[i], hp[i])));
            }
        }
        if let Some(best) = best {
            let mut shares = [0.; 5];
            let mut count = 0.;
            for i in 0..n {
                if scores[i] >= 8 && (gain[i], hp[i]) == best {
                    shares[i] = 1.;
                    count += 1.;
                }
            }
            shares.map(|s| s / count)
        } else {
            self.start(n, scores, next)
        }
    }
}

/// Seats are always in play order, beginning with the viewer.
#[derive(Clone, Copy, Default, Debug)]
pub struct Position {
    pub n: usize,
    pub score: Seats,
    pub hp: Seats,
    pub secret: Seats,
    pub hand: Seats,
    pub deck: u8,
    pub slots: u8,
}

impl Position {
    pub fn new(o: &Observation) -> Self {
        Self::relative(o, o.viewer.unwrap())
    }
    pub(super) fn relative(o: &Observation, me: usize) -> Self {
        let n = o.players.len();
        let mut b = Self {
            n,
            deck: o.deck_count as u8,
            slots: o.secret_slots.len() as u8,
            ..Default::default()
        };
        for i in 0..n {
            let p = &o.players[(i + me) % n];
            b.score[i] = p.score.min(7) as u8;
            b.hp[i] = p.hp;
            b.secret[i] = p.secret_count as u8;
            b.hand[i] = p.hand_count;
        }
        b
    }
    /// Public result of a successful cast, including gathering an available
    /// owl secret. Resolve empty hands and knockout *after* these effects.
    pub fn hit(mut self, caster: usize, spell: usize, die: u8) -> Self {
        let left = (caster + 1) % self.n;
        let right = (caster + self.n - 1) % self.n;
        self.hand[caster] -= 1;
        let heal = match spell {
            2 | 8 => 1,
            3 => die,
            _ => 0,
        };
        self.hp[caster] = (self.hp[caster] + heal).min(6);
        if spell == 4 && self.slots > 0 {
            self.slots -= 1;
            self.secret[caster] += 1;
        }
        for i in 0..self.n {
            if i == caster {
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
            self.hp[i] = self.hp[i].saturating_sub(damage);
        }
        self
    }

    pub(super) fn payout(&self, caster: usize, kill: bool, empty: bool) -> (Seats, Seats) {
        let mut hp = self.hp;
        let mut gains = [0; 5];
        for i in 0..self.n {
            if empty && i != caster {
                hp[i] = 0;
            }
            if hp[i] > 0 {
                gains[i] = self.secret[i] + if i == caster && (kill || empty) { 3 } else { 1 };
            }
        }
        (gains, hp)
    }

    pub fn finish(&self, table: &Table, caster: usize, kill: bool, empty: bool) -> Shares {
        let (gains, hp) = self.payout(caster, kill, empty);
        table.settle(self.n, self.score, gains, hp, (caster + 1) % self.n)
    }
}

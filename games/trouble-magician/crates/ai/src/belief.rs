//! Exact multiset posterior (at most C(12,7)=792 own hands). No privileged state inputs.
use crate::rng::Rng;
use magician_engine::{Action, Observation};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub type Hand = [u8; 9];
#[derive(Clone, Serialize, Deserialize)]
pub struct Hypothesis {
    pub hand: Hand,
    pub weight: f64,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Belief {
    pub hypotheses: Vec<Hypothesis>,
    pub unseen: Hand,
    pub round: u32,
    pub sequence: u64,
    pub seat: usize,
    pub hand_count: u8,
    pub resets: u64,
}
pub fn unseen(o: &Observation, seat: usize) -> Result<Hand, String> {
    if !(2..=5).contains(&o.players.len()) || seat >= o.players.len() {
        return Err("Invalid player count/viewer".into());
    }
    let mut counts = [0i16; 9];
    for (s, c) in counts.iter_mut().enumerate().skip(1) {
        *c = s as i16 - o.board[s] as i16;
    }
    for (i, p) in o.players.iter().enumerate() {
        if p.hand_count > 5 || p.hp > 6 {
            return Err("Invalid player observation".into());
        }
        if i != seat {
            let hand = p.hand.as_ref().ok_or("Missing visible opponent hand")?;
            if hand.len() != p.hand_count as usize {
                return Err("Hand count mismatch".into());
            }
            for &s in hand {
                if !(1..=8).contains(&s) {
                    return Err("Invalid stone".into());
                }
                counts[s as usize] -= 1;
            }
        }
    }
    for &s in o.players[seat].secrets.as_deref().unwrap_or_default() {
        if !(1..=8).contains(&s) {
            return Err("Invalid secret".into());
        }
        counts[s as usize] -= 1;
    }
    if counts.iter().any(|&c| c < 0) {
        return Err("Inconsistent visible stones".into());
    }
    let result = counts.map(|c| c as u8);
    if result.iter().sum::<u8>() < o.players[seat].hand_count {
        return Err("Insufficient unknown stones".into());
    }
    Ok(result)
}
/// The urn and the observer make the same small queries for each possible
/// hand. All entries are integers small enough to be exact in f64.
pub(crate) const COMBINATIONS: [[f64; 6]; 37] = {
    let mut c = [[0.; 6]; 37];
    let mut n = 0;
    while n <= 36 {
        c[n][0] = 1.;
        let mut k = 1;
        while k <= 5 && k <= n {
            c[n][k] = c[n - 1][k] + c[n - 1][k - 1];
            k += 1;
        }
        n += 1;
    }
    c
};

#[inline]
pub fn choose(n: u8, k: u8) -> f64 {
    if n <= 36 && k <= 5 {
        return COMBINATIONS[n as usize][k as usize];
    }
    product(n, k)
}

// The first three generations multiplied pre-divided ratios. A handful
// of deck sizes differ from an integer Pascal table by one ULP. Preserve
// those bits in the old policies, including the observation likelihoods.
#[inline]
pub(crate) fn legacy_choose(n: u8, k: u8) -> f64 {
    const LEGACY: [[f64; 6]; 37] = {
        let mut table = [[0.; 6]; 37];
        let mut n = 0;
        while n <= 36 {
            let mut k = 0;
            while k <= 5 {
                table[n][k] = product(n as u8, k as u8);
                k += 1;
            }
            n += 1;
        }
        table
    };
    if n <= 36 && k <= 5 {
        return LEGACY[n as usize][k as usize];
    }
    product(n, k)
}

const fn product(n: u8, k: u8) -> f64 {
    if k > n {
        return 0.0;
    }
    let k = if k < n - k { k } else { n - k };
    let mut v = 1.0;
    let mut i = 0;
    while i < k {
        v *= (n - i) as f64 / (i + 1) as f64;
        i += 1;
    }
    v
}
fn enumerate(pool: &Hand, n: u8) -> Vec<Hypothesis> {
    fn rec(s: usize, left: u8, pool: &Hand, h: &mut Hand, w: f64, out: &mut Vec<Hypothesis>) {
        if s == 9 {
            if left == 0 {
                out.push(Hypothesis {
                    hand: *h,
                    weight: w,
                });
            }
            return;
        }
        for k in 0..=pool[s].min(left) {
            h[s] = k;
            rec(s + 1, left - k, pool, h, w * choose(pool[s], k), out);
        }
        h[s] = 0;
    }
    let mut out = vec![];
    rec(1, n, pool, &mut [0; 9], 1.0, &mut out);
    out
}
impl Belief {
    pub fn new(o: &Observation) -> Result<Self, String> {
        let seat = o.viewer.ok_or("AI needs a participant observation")?;
        let u = unseen(o, seat)?;
        let mut b = Self {
            hypotheses: enumerate(&u, o.players[seat].hand_count),
            unseen: u,
            round: o.round,
            sequence: o.sequence,
            seat,
            hand_count: o.players[seat].hand_count,
            resets: 0,
        };
        b.normalize()?;
        Ok(b)
    }
    pub(crate) fn normalize(&mut self) -> Result<(), String> {
        self.normalize_above(1e-16)
    }
    fn normalize_above(&mut self, cutoff: f64) -> Result<(), String> {
        self.hypotheses
            .retain(|h| h.weight > cutoff && h.weight.is_finite());
        let sum: f64 = self.hypotheses.iter().map(|h| h.weight).sum();
        if sum <= 0.0 {
            return Err("Empty belief".into());
        }
        for h in &mut self.hypotheses {
            h.weight /= sum;
        }
        Ok(())
    }
    pub fn update(&mut self, o: &Observation) -> Result<(), String> {
        self.condition(o, false)
    }
    /// New opponent models can assign tiny likelihoods to surprising but
    /// perfectly legal play. Only physical evidence may eliminate a hand.
    pub(crate) fn update_supported(&mut self, o: &Observation) -> Result<(), String> {
        self.condition(o, true)
    }
    fn condition(&mut self, o: &Observation, full_support: bool) -> Result<(), String> {
        let cutoff = if full_support { 0. } else { 1e-16 };
        if o.round != self.round || o.viewer != Some(self.seat) {
            let resets = self.resets;
            *self = Self::new(o)?;
            self.resets = resets;
            return Ok(());
        }
        if o.sequence <= self.sequence {
            return Ok(());
        }
        if o.sequence > self.sequence + 1 {
            return self.recover(o);
        }
        let target = unseen(o, self.seat)?;
        if let Some(t) = &o.last_transition
            && t.player == self.seat
            && t.sequence == o.sequence
            && let Action::Cast { spell } = t.action
        {
            if t.success == Some(true) {
                self.hypotheses.retain(|h| h.hand[spell as usize] > 0);
                for h in &mut self.hypotheses {
                    h.hand[spell as usize] -= 1;
                }
                self.unseen[spell as usize] = self.unseen[spell as usize].saturating_sub(1);
                self.hand_count = self.hand_count.saturating_sub(1);
            } else if t.success == Some(false) {
                self.hypotheses.retain(|h| h.hand[spell as usize] == 0);
            }
        }
        // The same hand is never changed by another player. New visible stones condition the outside bag.
        let mut removed = [0; 9];
        for s in 1..=8 {
            if target[s] > self.unseen[s] {
                return self.recover(o);
            }
            removed[s] = self.unseen[s] - target[s];
        }
        for h in &mut self.hypotheses {
            for s in 1..=8 {
                h.weight *= choose(self.unseen[s].saturating_sub(h.hand[s]), removed[s]);
            }
        }
        self.unseen = target;
        if self.normalize_above(cutoff).is_err() {
            return self.recover(o);
        }
        let new_count = o.players[self.seat].hand_count;
        if new_count > self.hand_count {
            let drawn = new_count - self.hand_count;
            let mut merged = BTreeMap::<Hand, f64>::new();
            for h in &self.hypotheses {
                let bag = std::array::from_fn(|s| self.unseen[s].saturating_sub(h.hand[s]));
                let total = bag.iter().sum();
                let denom = if full_support {
                    choose(total, drawn)
                } else {
                    legacy_choose(total, drawn)
                };
                if denom <= 0.0 {
                    continue;
                }
                for d in enumerate(&bag, drawn) {
                    let hand = std::array::from_fn(|s| h.hand[s] + d.hand[s]);
                    *merged.entry(hand).or_default() += h.weight * d.weight / denom;
                }
            }
            self.hypotheses = merged
                .into_iter()
                .map(|(hand, weight)| Hypothesis { hand, weight })
                .collect();
        } else if new_count < self.hand_count {
            return self.recover(o);
        }
        self.hand_count = new_count;
        self.sequence = o.sequence;
        if self.normalize_above(cutoff).is_err() {
            return self.recover(o);
        }
        Ok(())
    }
    fn recover(&mut self, o: &Observation) -> Result<(), String> {
        let resets = self.resets + 1;
        *self = Self::new(o)?;
        self.resets = resets;
        Ok(())
    }
    pub fn probabilities(&self) -> [f64; 9] {
        let mut p = [0.0; 9];
        for h in &self.hypotheses {
            for (s, v) in p.iter_mut().enumerate().skip(1) {
                if h.hand[s] > 0 {
                    *v += h.weight;
                }
            }
        }
        p
    }
    pub fn sample(&self, rng: &mut Rng) -> Hand {
        let mut x = rng.unit();
        for h in &self.hypotheses {
            x -= h.weight;
            if x <= 0.0 {
                return h.hand;
            }
        }
        self.hypotheses.last().unwrap().hand
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::Game;
    #[test]
    fn posterior_contains_truth_after_every_step() {
        for seed in 0..30 {
            let mut g = Game::new(4, seed, 0).unwrap();
            let mut b: Vec<Belief> = (0..4)
                .map(|s| Belief::new(&g.observe(Some(s))).unwrap())
                .collect();
            let mut rng = Rng(seed + 93);
            for _ in 0..350 {
                if g.phase == magician_engine::Phase::Finished {
                    break;
                }
                let legal = g.legal_actions(g.turn);
                g.step(g.turn, legal[rng.index(legal.len())].clone())
                    .unwrap();
                for s in 0..4 {
                    b[s].update(&g.observe(Some(s))).unwrap();
                    assert_eq!(b[s].resets, 0);
                    assert!(b[s].hypotheses.iter().any(|h| h.hand == g.players[s].hand));
                    assert!(
                        (b[s].hypotheses.iter().map(|h| h.weight).sum::<f64>() - 1.0).abs() < 1e-9
                    );
                }
            }
        }
    }
    #[test]
    fn cached_combinations_match_the_product_including_impossible_draws() {
        for n in 0..=36u8 {
            for k in 0..=5 {
                let mut exact = f64::from(k <= n);
                for i in 0..k.min(n) {
                    exact = exact * f64::from(n - i) / f64::from(i + 1);
                }
                assert_eq!(choose(n, k), exact);
                let mut old = f64::from(k <= n);
                for i in 0..k.min(n.saturating_sub(k)) {
                    old *= f64::from(n - i) / f64::from(i + 1);
                }
                assert_eq!(legacy_choose(n, k), old);
            }
        }
        assert_eq!(choose(36, 31), choose(36, 5));
        assert_eq!(choose(37, 2), 666.);
    }
    #[test]
    fn hypergeometric_prior() {
        let g = Game::new(2, 5, 0).unwrap();
        let o = g.observe(Some(0));
        let b = Belief::new(&o).unwrap();
        let n: u8 = b.unseen.iter().sum();
        for s in 1..=8 {
            let expected = 1.0 - choose(n - b.unseen[s], 5) / choose(n, 5);
            assert!((b.probabilities()[s] - expected).abs() < 1e-10);
        }
    }
}

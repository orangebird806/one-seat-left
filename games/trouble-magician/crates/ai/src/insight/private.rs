//! Condition the action model on what the *viewer* knows about the speaker.
//! The speaker's hand is visible to the viewer. Their secrets are not. For a
//! hypothetical viewer hand, integrate how many copies of a given spell could
//! be in the speaker's secrets. The marginal for a single identity treats the
//! other secret faces as unknown, not as independent additional evidence.
use super::{physical::Chances, reader::unit};
use crate::belief::{Hand, choose};
use magician_engine::Observation;

pub const FIXED: usize = 40;
pub const EXTRA: usize = FIXED + 8 * 11;
type Distribution = [[f64; 5]; 9];

fn distribution(total: u8, draws: u8) -> Distribution {
    let mut result = [[0.; 5]; 9];
    for k in 0..=total.min(8) {
        for j in 0..=draws.min(k) {
            result[k as usize][j as usize] =
                choose(k, j) * choose(total - k, draws - j) / choose(total, draws);
        }
    }
    result
}

pub struct Perspective {
    pub fixed: [f32; FIXED],
    visible: Hand,
    mine: Hand,
    known: Hand,
    draws: usize,
    observer: Distribution,
    speaker: Distribution,
}

impl Perspective {
    pub fn new(o: &Observation, actor: usize) -> Self {
        let me = o.viewer.unwrap();
        assert_ne!(actor, me);
        let n = o.players.len();
        let a = &o.players[actor];
        let mut visible = [0; 9];
        let mut mine = [0; 9];
        for &s in a.hand.as_deref().unwrap() {
            visible[s as usize] += 1;
        }
        for &s in o.players[me].secrets.as_deref().unwrap_or_default() {
            mine[s as usize] += 1;
        }
        let draws = a.secret_count;
        let total = o.deck_count as u8 + 4;
        let unknown = total - o.players[me].secret_count as u8;
        let mut fixed = [0.; FIXED];
        fixed[(me + n - actor) % n - 1] = 1.;
        fixed[4] = draws as f32 / 4.;
        fixed[5] = o.players[me].secret_count as f32 / 4.;
        fixed[6] = draws as f32 / f32::from(unknown.max(1));
        fixed[7] = f32::from(draws > 0);
        let known = std::array::from_fn(|i| visible[i] + mine[i]);
        for s in 1..=8 {
            let k = 8 + (s - 1) * 4;
            fixed[k] = visible[s] as f32 / 5.;
            fixed[k + 1] = f32::from(visible[s] > 0);
            fixed[k + 2] = mine[s] as f32 / 4.;
            fixed[k + 3] = f32::from(mine[s] > 0);
        }
        Self {
            fixed: fixed.map(unit),
            visible,
            mine,
            known,
            draws,
            observer: distribution(unknown, draws as u8),
            speaker: distribution(total, draws as u8),
        }
    }

    /// Under the physical model, k held copies leave pool[s]-k copies in
    /// the external bag. Bayes' rule gives the speaker's marginal for each
    /// observed secret count j. Average it over the viewer's possible j's.
    fn adjusted(&self, s: usize, copies: u8, p: &Chances) -> (f64, f64, f64, f64) {
        let raw = p.prob[s];
        if self.draws == 0 {
            return (raw, raw * raw, p.many[s], f64::from(raw <= 1e-10));
        }
        let outside = copies.saturating_sub(self.known[s]) as usize;
        let mut average = 0.;
        let mut square = 0.;
        let mut repeat = 0.;
        let mut ruled_out = 0.;
        for j in 0..=self.draws {
            let w = self.observer[outside][j];
            if w == 0. {
                continue;
            }
            let mut den = 0.;
            let mut any = 0.;
            let mut many = 0.;
            for k in 0..=usize::from(copies).min(5) {
                let branch = p.counts[s][k] * self.speaker[copies as usize - k][j];
                den += branch;
                if k > 0 {
                    any += branch;
                }
                if k > 1 {
                    many += branch;
                }
            }
            let q = if den > 0. { any / den } else { raw };
            average += w * q;
            square += w * q * q;
            repeat += w * if den > 0. { many / den } else { p.many[s] };
            ruled_out += w * f64::from(q <= 1e-10);
        }
        (average, square, repeat, ruled_out)
    }

    pub fn variable(&self, pool: Hand, p: &Chances) -> [f32; EXTRA - FIXED] {
        let mut x = [0.; EXTRA - FIXED];
        for s in 1..=8 {
            let outside = pool[s].saturating_sub(self.known[s]);
            let (q, square, repeat, ruled_out) = self.adjusted(s, pool[s], p);
            let k = (s - 1) * 11;
            x[k..k + 11].copy_from_slice(&[
                outside as f32 / 8.,
                f32::from(outside == 0),
                f32::from(pool[s] == self.visible[s]),
                f32::from(pool[s] == self.mine[s]),
                (1. - self.observer[outside as usize][0]) as f32,
                q as f32,
                (0.5 + (q - p.prob[s]) * 2.) as f32,
                if self.draws > 0 {
                    (square - q * q).max(0.).sqrt() as f32 * 2.
                } else {
                    0.
                },
                repeat as f32,
                ruled_out as f32,
                (1. - p.counts[s][..3].iter().sum::<f64>()) as f32,
            ]);
        }
        x.map(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::insight::{History, observer::View};
    use magician_engine::Game;

    #[test]
    fn speaker_secret_marginals_match_direct_counting_at_deal() {
        for n in 2..=5 {
            for draws in 0..=4 {
                for private in 0..=4 - draws {
                    let mut g = Game::new(n, 385 + draws as u64, 1).unwrap();
                    for j in 0..draws + private {
                        g.players[usize::from(j < draws)]
                            .secrets
                            .push(g.secret_pool[j].take().unwrap());
                    }
                    let mut h = History::default();
                    let o = g.observe(Some(0));
                    h.update(&o);
                    let view = View::new(&o, 1, &h);
                    let pool = std::array::from_fn(|s| view.frame.pool[s] - g.players[0].hand[s]);
                    let a = Perspective::new(&o, 1);
                    let chances = view.weights.with_counts(pool);
                    let left = view.frame.total - draws as u8;
                    for s in 1..=8 {
                        let (q, _, many, _) = a.adjusted(s, pool[s], &chances);
                        // With no cast history, condition on knowing j secrets of
                        // this identity and draw the five stones from the rest.
                        let mut expected = 0.;
                        let mut repeats = 0.;
                        for j in 0..=pool[s].min(draws as u8) {
                            let w = a.observer[(pool[s] - a.known[s]) as usize][j as usize];
                            let copies = pool[s] - j;
                            let none = choose(left - copies, 5) / choose(left, 5);
                            let one =
                                f64::from(copies) * choose(left - copies, 4) / choose(left, 5);
                            expected += w * (1. - none);
                            repeats += w * (1. - none - one);
                        }
                        assert!((expected - q).abs() < 1e-10);
                        assert!((repeats - many).abs() < 1e-10);
                    }
                }
            }
        }
    }
}

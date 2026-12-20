//! Second-generation likelihoods use a counterfactual public urn model for
//! the acting player. The viewer supplies a possible own hand, not their real one.
//! A player's privately collected secret faces are marginalized as unknown.
use super::{
    History,
    motives::{self, Motives},
    physical::EvidenceWeights,
    private::{self, Perspective},
    reader::{COMMON, Frame, unit},
    sequence::{self, Sequence},
};
use crate::{
    belief::{Hand, choose},
    policy::{self, Weights},
};
use magician_engine::{Action, Observation};

pub const INPUT: usize = 320;
pub const WIDE: usize = INPUT + sequence::EXTRA;
pub const RICH: usize = WIDE + motives::EXTRA;
pub const INFORMED: usize = RICH + private::EXTRA;
pub const SEQUENTIAL: usize = RICH + super::opportunities::EXTRA;
pub const STYLES: usize = 8;
const VARIABLE: usize = 208;

pub struct View {
    pub base: [f32; INPUT],
    detail: Option<Box<Sequence>>,
    motives: Option<Box<Motives>>,
    perspective: Option<Box<Perspective>>,
    choices: Option<Box<[f32; super::opportunities::EXTRA]>>,
    incentive: Option<super::signal::Incentive>,
    pub cards: Option<usize>,
    pub frame: Frame,
    pub weights: EvidenceWeights,
    pub scores: [[[f64; 9]; 2]; 2],
    pub legal: [bool; 9],
}

impl View {
    pub fn new(o: &Observation, actor: usize, h: &History) -> Self {
        let frame = Frame::new(o, actor, h);
        let n = o.players.len();
        let me = o.viewer.unwrap();
        let memory = &h.seats[actor];
        let weights = EvidenceWeights::new(memory);
        let mut base = [0.; INPUT];
        base[..COMMON].copy_from_slice(&frame.common);
        for s in 1..=8 {
            let i = COMMON + (s - 1) * 4;
            base[i..i + 4].copy_from_slice(&[
                unit(memory.first[s] as f32 / 3.),
                unit(memory.recent_first[s] as f32 / 2.),
                unit(memory.failed[s] as f32 / 3.),
                unit(o.board[s] as f32 / s as f32),
            ]);
        }
        let mut cards = None;
        for i in 1..n {
            let other = (actor + i) % n;
            let row = 176 + (i - 1) * 8;
            if other == me {
                cards = Some(row);
            } else {
                for &s in o.players[other].hand.as_deref().unwrap_or_default() {
                    base[row + s as usize - 1] += 0.2;
                }
            }
        }
        let mut perspective = o.clone();
        perspective.events.clear();
        perspective.viewer = Some(actor);
        perspective.legal_actions = (o.minimum..=8)
            .map(|spell| Action::Cast { spell })
            .collect();
        if frame.common[4] > 0. {
            perspective.legal_actions.push(Action::Stop);
        }
        let mut scores = [[[0.; 9]; 2]; 2];
        let mut legal = [false; 9];
        for (i, w) in [
            Weights::default(),
            Weights {
                damage: 0.7,
                risk: 0.65,
                ..Default::default()
            },
        ]
        .iter()
        .enumerate()
        {
            for (side, row) in scores[i].iter_mut().enumerate() {
                let endpoints = policy::tactical_values_with(&perspective, &[side as f64; 9], w);
                for (a, v) in endpoints {
                    let k = policy::action_id(&a);
                    legal[k] = true;
                    row[k] = v;
                }
            }
        }
        Self {
            base,
            cards,
            frame,
            weights,
            scores,
            legal,
            detail: None,
            motives: None,
            perspective: None,
            choices: None,
            incentive: None,
        }
    }

    pub fn detailed(o: &Observation, actor: usize, h: &History) -> Self {
        let mut v = Self::new(o, actor, h);
        v.detail = Some(Box::new(Sequence::new(o, actor, h)));
        v
    }

    pub fn rich(o: &Observation, actor: usize, h: &History) -> Self {
        let mut v = Self::detailed(o, actor, h);
        v.motives = Some(Box::new(Motives::new(o, actor, h)));
        v
    }

    pub fn informed(o: &Observation, actor: usize, h: &History) -> Self {
        let mut v = Self::rich(o, actor, h);
        v.perspective = Some(Box::new(Perspective::new(o, actor)));
        v
    }

    pub fn sequential(o: &Observation, actor: usize, h: &History) -> Self {
        let mut v = Self::rich(o, actor, h);
        v.choices = Some(Box::new(h.choices.encode(actor, o.players.len())));
        v
    }

    pub fn encode_sequential(&self, hand: &Hand) -> [f32; SEQUENTIAL] {
        let mut x = [0.; SEQUENTIAL];
        x[..RICH].copy_from_slice(&self.encode_rich(hand));
        x[RICH..].copy_from_slice(self.choices.as_ref().unwrap().as_slice());
        x
    }

    pub fn encode_informed(&self, hand: &Hand) -> [f32; INFORMED] {
        let (base, extra) = self.details(hand);
        let motives = self.motives.as_ref().unwrap();
        let mut x = [0.; INFORMED];
        x[..WIDE].copy_from_slice(&base);
        x[WIDE..WIDE + motives::FIXED].copy_from_slice(&motives.fixed);
        x[WIDE + motives::FIXED..RICH].copy_from_slice(&motives.variable(self, &base));
        x[RICH..RICH + private::FIXED].copy_from_slice(&self.perspective.as_ref().unwrap().fixed);
        x[RICH + private::FIXED..].copy_from_slice(&extra.unwrap());
        x
    }

    pub fn encode_rich(&self, hand: &Hand) -> [f32; RICH] {
        let base = self.encode_detailed(hand);
        let motives = self.motives.as_ref().unwrap();
        let mut x = [0.; RICH];
        x[..WIDE].copy_from_slice(&base);
        x[WIDE..WIDE + motives::FIXED].copy_from_slice(&motives.fixed);
        x[WIDE + motives::FIXED..].copy_from_slice(&motives.variable(self, &base));
        x
    }

    /// Hypothesis-dependent portion. Subtracting the viewer's hypothetical
    /// stones from this player's unseen bag never uses the actual deck.
    pub fn variable(&self, hand: &Hand) -> [f32; INPUT - VARIABLE] {
        let f = &self.frame;
        let pool = std::array::from_fn(|s| f.pool[s] - hand[s]);
        let chances = self.weights.at(pool);
        self.variables(pool, &chances)
    }

    fn variables(&self, pool: Hand, chances: &super::physical::Chances) -> [f32; INPUT - VARIABLE] {
        let f = &self.frame;
        let mut x = [0.; INPUT - VARIABLE];
        let mut eval = [[0.; 9]; 2];
        let mut best = [0, 0];
        let mut safest = 0;
        let mut naive = 0;
        let denom = choose(f.total, f.hand);
        for s in 1..=8 {
            let p = chances.prob[s];
            if self.legal[s] {
                if pool[s] >= pool[naive] {
                    naive = s;
                }
                if p >= chances.prob[safest] - 1e-10 {
                    safest = s;
                }
            }
            for i in 0..2 {
                eval[i][s] = self.scores[i][0][s] * (1. - p) + self.scores[i][1][s] * p;
                if self.legal[s] && (!self.legal[best[i]] || eval[i][s] > eval[i][best[i]] + 1e-10)
                {
                    best[i] = s;
                }
            }
        }
        for s in 1..=8 {
            let i = (s - 1) * 14;
            let prior = (1. - choose(f.total - pool[s], f.hand) / denom) as f32;
            x[i..i + 14].copy_from_slice(&[
                pool[s] as f32 / 8.,
                f32::from(pool[s] == 0),
                prior,
                f32::from(naive == s),
                chances.prob[s] as f32,
                chances.many[s] as f32,
                f32::from(chances.prob[s] < 1e-10),
                f32::from(safest == s),
                f32::from(best[0] == s),
                (0.5 + eval[0][s] * 0.25) as f32,
                (1. + (eval[0][s] - eval[0][best[0]]) * 0.8) as f32,
                (0.5 + eval[1][s] * 0.25) as f32,
                (1. + (eval[1][s] - eval[1][best[1]]) * 0.8) as f32,
                f32::from(best[1] == s),
            ]);
        }
        x.map(unit)
    }
    pub fn encode_detailed(&self, hand: &Hand) -> [f32; WIDE] {
        self.details(hand).0
    }

    fn details(
        &self,
        hand: &Hand,
    ) -> ([f32; WIDE], Option<[f32; private::EXTRA - private::FIXED]>) {
        let mut x = [0.; WIDE];
        let detail = self.detail.as_deref().unwrap();
        let pool = std::array::from_fn(|s| self.frame.pool[s] - hand[s]);
        let (chances, extra) = if let Some(viewer) = &self.perspective {
            let c = self.weights.with_counts(pool);
            let extra = viewer.variable(pool, &c);
            (c, Some(extra))
        } else {
            (self.weights.with_pairs(pool), None)
        };
        x[..VARIABLE].copy_from_slice(&self.base[..VARIABLE]);
        if let Some(start) = self.cards {
            for s in 1..=8 {
                x[start + s - 1] = hand[s] as f32 / 5.;
            }
        }
        x[VARIABLE..INPUT].copy_from_slice(&self.variables(pool, &chances));
        x[INPUT..INPUT + sequence::FIXED].copy_from_slice(&detail.fixed);
        x[INPUT + sequence::FIXED..].copy_from_slice(&detail.variable(self, &chances));
        (x, extra)
    }

    pub fn encode(&self, hand: &Hand) -> [f32; INPUT] {
        let mut x = self.base;
        if let Some(start) = self.cards {
            for s in 1..=8 {
                x[start + s - 1] = hand[s] as f32 / 5.;
            }
        }
        x[VARIABLE..].copy_from_slice(&self.variable(hand));
        x
    }
}

use super::net::{self, Matrix};
use crate::belief::Belief;
use serde::{Deserialize, Serialize};

const OUTPUT: usize = STYLES * 9;
const FAMILIES: usize = STYLES + 4;
const REFINED: usize = (STYLES + 2) * 9;
const SIGNALS: usize = FAMILIES * 9;
type Mixture = [f64; FAMILIES];

/// The continuation models use the original eight classes. Some observers
/// infer finer distinctions between generations of search policies. Merge
/// these only at the interface to the continuation model.
fn coarse(mass: Mixture) -> [f64; STYLES] {
    let mut p: [f64; STYLES] = mass[..STYLES].try_into().unwrap();
    p[6] += mass[8] + mass[9] + mass[10] + mass[11];
    p
}

fn initial(opt: Options, outputs: usize) -> Mixture {
    let prior = opt.prior;
    let mut p = [0.; FAMILIES];
    p[..STYLES].copy_from_slice(&prior);
    if outputs == SIGNALS {
        // Keep the total prior for turn search unchanged. Heads 10 and 11
        // represent players who consider all listeners or just the next.
        let exposure = opt.exposure.clamp(0., 1.);
        let ordinary = 1. - exposure;
        p[6] = (0.20 + 0.12 * ordinary) * prior[6];
        p[8] = (0.10 + 0.06 * ordinary) * prior[6];
        p[9] = (0.35 + 0.17 * ordinary) * prior[6];
        p[10] = 0.20 * exposure * prior[6];
        p[11] = 0.15 * exposure * prior[6];
        if opt.exposure > 1. {
            // Tables with many strong listeners can shift towards players
            // who hide information from everyone, not only the next seat.
            let shift = (opt.exposure - 1.).min(1.);
            for (head, target) in [(6, 0.05), (8, 0.02), (9, 0.13), (10, 0.70), (11, 0.10)] {
                p[head] += (target * prior[6] - p[head]) * shift;
            }
        }
    } else if outputs == REFINED {
        p[6] = 0.32 * prior[6];
        p[8] = 0.16 * prior[6];
        p[9] = 0.52 * prior[6];
    }
    p
}

pub struct Observer(Core);

// Dispatch once per observation, keeping the hot per-hand loop specialized.
enum Core {
    Regular(Box<Brain<192, 128, 96>>),
    Large(Box<Brain<320, 192, 128>>),
    Refined(Box<Brain<192, 128, 96, REFINED>>),
    Signals(Box<Brain<192, 128, 96, SIGNALS>>),
}

impl Observer {
    pub fn load(bytes: &[u8]) -> Result<Self, String> {
        match bytes.get(12..16) {
            Some(width) if width == 192u32.to_le_bytes() => {
                if let Ok(regular) = Brain::load(bytes) {
                    Ok(Self(Core::Regular(Box::new(regular))))
                } else if let Ok(refined) = Brain::load(bytes) {
                    Ok(Self(Core::Refined(Box::new(refined))))
                } else {
                    Ok(Self(Core::Signals(Box::new(Brain::load(bytes)?))))
                }
            }
            Some(width) if width == 320u32.to_le_bytes() => {
                Ok(Self(Core::Large(Box::new(Brain::load(bytes)?))))
            }
            _ => Err("Unsupported opponent model width".into()),
        }
    }

    pub fn predict(&self, x: &[f32]) -> Vec<f32> {
        match &self.0 {
            Core::Regular(m) => m.predict(x).to_vec(),
            Core::Large(m) => m.predict(x).to_vec(),
            Core::Refined(m) => m.predict(x).to_vec(),
            Core::Signals(m) => m.predict(x).to_vec(),
        }
    }

    pub(super) fn extra_inputs(&self) -> usize {
        match &self.0 {
            Core::Regular(m) => m.extra.as_ref().map_or(0, Vec::len),
            Core::Large(m) => m.extra.as_ref().map_or(0, Vec::len),
            Core::Refined(m) => m.extra.as_ref().map_or(0, Vec::len),
            Core::Signals(m) => m.extra.as_ref().map_or(0, Vec::len),
        }
    }
}

struct Brain<const WIDTH: usize, const MID: usize, const END: usize, const O: usize = OUTPUT> {
    input: Matrix<INPUT, WIDTH>,
    extra: Option<Vec<[f32; WIDTH]>>,
    second: Matrix<WIDTH, MID>,
    third: Matrix<MID, END>,
    output: Matrix<END, O>,
}

impl<const WIDTH: usize, const MID: usize, const END: usize, const O: usize>
    Brain<WIDTH, MID, END, O>
{
    fn load(mut bytes: &[u8]) -> Result<Self, String> {
        net::header(&mut bytes, 4)?;
        let (input, extra) = if bytes.starts_with(&(SEQUENTIAL as u32).to_le_bytes()) {
            let mut wide = Matrix::<SEQUENTIAL, WIDTH>::read(&mut bytes)?;
            let extra = wide.rows.split_off(INPUT);
            (
                Matrix {
                    bias: wide.bias,
                    rows: wide.rows,
                },
                Some(extra),
            )
        } else if bytes.starts_with(&(INFORMED as u32).to_le_bytes()) {
            let mut wide = Matrix::<INFORMED, WIDTH>::read(&mut bytes)?;
            let extra = wide.rows.split_off(INPUT);
            (
                Matrix {
                    bias: wide.bias,
                    rows: wide.rows,
                },
                Some(extra),
            )
        } else if bytes.starts_with(&(RICH as u32).to_le_bytes()) {
            let mut wide = Matrix::<RICH, WIDTH>::read(&mut bytes)?;
            let extra = wide.rows.split_off(INPUT);
            (
                Matrix {
                    bias: wide.bias,
                    rows: wide.rows,
                },
                Some(extra),
            )
        } else if bytes.starts_with(&(WIDE as u32).to_le_bytes()) {
            let mut wide = Matrix::<WIDE, WIDTH>::read(&mut bytes)?;
            let extra = wide.rows.split_off(INPUT);
            (
                Matrix {
                    bias: wide.bias,
                    rows: wide.rows,
                },
                Some(extra),
            )
        } else {
            (Matrix::read(&mut bytes)?, None)
        };
        let model = Self {
            input,
            extra,
            second: Matrix::read(&mut bytes)?,
            third: Matrix::read(&mut bytes)?,
            output: Matrix::read(&mut bytes)?,
        };
        if !bytes.is_empty() {
            return Err("Trailing opponent model bytes".into());
        }
        Ok(model)
    }

    #[inline]
    fn finish(&self, x: &[f32; WIDTH]) -> [f32; O] {
        let y = self.second.relu_linear(x);
        let z = self.third.relu_linear(&y);
        self.output.relu_linear(&z)
    }
    /// Reference path for checking exports and the cached likelihood calculation.
    fn predict(&self, x: &[f32]) -> [f32; O] {
        assert_eq!(x.len(), INPUT + self.extra.as_ref().map_or(0, Vec::len));
        let mut layer = self.input.linear(x[..INPUT].try_into().unwrap());
        if let Some(rows) = &self.extra {
            for (&v, row) in x[INPUT..].iter().zip(rows) {
                if v != 0. {
                    net::add(&mut layer, row, v);
                }
            }
        }
        self.finish(&layer)
    }

    fn likelihood(
        &self,
        v: &View,
        hand: &Hand,
        base: &[f32; WIDTH],
        id: usize,
        min: usize,
    ) -> Mixture {
        let mut x = *base;
        if let Some(start) = v.cards {
            for s in 1..=8 {
                if hand[s] > 0 {
                    net::add(&mut x, &self.input.rows[start + s - 1], hand[s] as f32 / 5.);
                }
            }
        }
        if let Some(rows) = &self.extra {
            let (features, perspective) = v.details(hand);
            let common: &[f32; INPUT - VARIABLE] = features[VARIABLE..INPUT].try_into().unwrap();
            let follow: &[f32; sequence::VARIABLE] =
                features[INPUT + sequence::FIXED..].try_into().unwrap();
            net::add_sparse(&mut x, &self.input.rows[VARIABLE..], common, |a| a != 0.);
            net::add_sparse(&mut x, &rows[sequence::FIXED..], follow, |a| a != 0.);
            if let Some(motives) = &v.motives {
                let extra = motives.variable(v, &features);
                net::add_sparse(
                    &mut x,
                    &rows[sequence::EXTRA + motives::FIXED..],
                    &extra,
                    |a| a != 0.,
                );
            }
            if let Some(values) = &perspective {
                net::add_sparse(
                    &mut x,
                    &rows[RICH - INPUT + private::FIXED..],
                    values,
                    |a| a != 0.,
                );
            }
        } else {
            let features = v.variable(hand);
            net::add_sparse(&mut x, &self.input.rows[VARIABLE..], &features, |a| a != 0.);
        }
        let logits = self.finish(&x);
        let mut result = [0.; FAMILIES];
        for (k, head) in logits.as_chunks::<9>().0.iter().enumerate() {
            let mut top = if v.legal[0] {
                head[0]
            } else {
                f32::NEG_INFINITY
            };
            for &x in &head[min..] {
                top = top.max(x);
            }
            let mut sum = if v.legal[0] {
                (head[0] - top).exp()
            } else {
                0.
            };
            for &x in &head[min..] {
                sum += (x - top).exp();
            }
            result[k] = f64::from((head[id] - top).exp() / sum);
        }
        result
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub recall: bool,
    pub timeline: bool,
    pub power: f64,
    /// Prior chance of a deliberate dragon call in a critical finish.
    pub bluff: f64,
    pub contextual: bool,
    /// Scale the two concealment styles' prior mass while keeping the
    /// overall turn-search prior fixed. Has no effect on older readers.
    pub exposure: f64,
    /// Prior probability that some opponents share an action model.
    pub shared: f64,
    pub noise: f64,
    pub forget: f64,
    pub joint: bool,
    pub prior: [f64; STYLES],
}

impl Default for Options {
    fn default() -> Self {
        Self {
            recall: false,
            timeline: false,
            power: 0.95,
            bluff: 0.,
            contextual: false,
            exposure: 1.,
            shared: 0.,
            noise: 0.025,
            forget: 0.012,
            joint: true,
            prior: [0.25, 0.14, 0.06, 0.09, 0.05, 0.10, 0.2, 0.11],
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Style {
    prior: Mixture,
    // Opportunities to see someone else's dragon and calls known to be bluffs.
    #[serde(default)]
    dragon_chances: u32,
    #[serde(default)]
    dragon_calls: u32,
    /// A predecessor can see our hand, which we cannot see ourselves. Record
    /// their first action but defer labelling it until we prove we held #1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dragon_probe: Option<bool>,
    // Response as a listener to proven feints, including feints by others.
    #[serde(default)]
    heard: u32,
    #[serde(default)]
    resisted: u32,
    /// P(style | this possible hand, public evidence), in Belief's hand order.
    by_hand: Vec<Mixture>,
}

/// A soft prior over partitions of the other three seats. Under the
/// independent model their families are drawn separately. Otherwise a pair
/// (chosen uniformly) or all three have the same family. For a proposed
/// actor family k the likelihood ratios of the four tied models are
/// a[k]/p[k], b[k]/p[k], sum(a*b/p), and a[k]*b[k]/p[k]^2. No style label
/// or hand from a room is used. We keep each seat's own filter separate:
/// using a pooled posterior to update a second filter would count old
/// evidence twice. After a refill these filters are marginal approximations.
fn alignment(p: &Mixture, a: &Mixture, b: &Mixture, strength: f64) -> Mixture {
    let inv = p.map(|v| if v > 0. { 1. / v } else { 0. });
    let pair: f64 = (0..FAMILIES).map(|k| a[k] * b[k] * inv[k]).sum();
    std::array::from_fn(|k| {
        let r = a[k] * inv[k];
        let s = b[k] * inv[k];
        (1. - strength) + strength * ((r + s + pair) / 6. + r * s / 2.)
    })
}

impl Style {
    fn row<'a>(&'a self, h: usize, default: &'a Mixture) -> &'a Mixture {
        if let Some(dist) = self.by_hand.get(h) {
            dist
        } else if self.prior == [0.; FAMILIES] {
            default
        } else {
            &self.prior
        }
    }
    fn bluff_rate(&self, base: f64) -> f64 {
        // Two prior opportunities avoid immediately trusting a single trick.
        (2. * base + self.dragon_calls as f64) / (2. + self.dragon_chances as f64)
    }

    fn reveal_dragon(&mut self, confirmed: bool) {
        if let Some(called) = self.dragon_probe.take().filter(|_| confirmed) {
            self.dragon_chances = self.dragon_chances.saturating_add(1);
            self.dragon_calls = self.dragon_calls.saturating_add(u32::from(called));
        }
    }
    fn collapse(&mut self, b: &Belief) {
        if !self.by_hand.is_empty() {
            let mut result = [0.; FAMILIES];
            for (h, row) in b.hypotheses.iter().zip(&self.by_hand) {
                for k in 0..FAMILIES {
                    result[k] += h.weight * row[k];
                }
            }
            self.prior = result;
            self.by_hand.clear();
        }
    }
    fn evidence<const W: usize, const M: usize, const E: usize, const O: usize>(
        &mut self,
        b: &mut Belief,
        view: &View,
        model: &Brain<W, M, E, O>,
        opt: Options,
        declaration: (usize, usize),
        peers: &[Mixture],
    ) {
        let (id, min) = declaration;
        let prior = initial(opt, O);
        if self.prior == [0.; FAMILIES] {
            self.prior = prior;
        }
        if self.by_hand.len() != b.hypotheses.len() {
            self.by_hand = vec![self.prior; b.hypotheses.len()];
        }
        let uniform = 1. / (9 - min + usize::from(view.legal[0])) as f64;
        let mut base = model.input.linear(&view.base);
        if let Some(rows) = &model.extra {
            for (&a, row) in view.detail.as_ref().unwrap().fixed.iter().zip(rows) {
                if a != 0. {
                    net::add(&mut base, row, a);
                }
            }
            if let Some(m) = &view.motives {
                for (&a, row) in m.fixed.iter().zip(&rows[sequence::EXTRA..]) {
                    if a != 0. {
                        net::add(&mut base, row, a);
                    }
                }
            }
            if let Some(p) = &view.perspective {
                for (&a, row) in p.fixed.iter().zip(&rows[RICH - INPUT..]) {
                    if a != 0. {
                        net::add(&mut base, row, a);
                    }
                }
            }
            if let Some(choices) = &view.choices {
                for (&a, row) in choices.iter().zip(&rows[RICH - INPUT..]) {
                    if a != 0. {
                        net::add(&mut base, row, a);
                    }
                }
            }
        }
        let informed = view.incentive.as_ref().map(|v| {
            (
                v,
                self.bluff_rate(0.),
                self.bluff_rate(1.) - self.bluff_rate(0.),
            )
        });
        for (i, (h, styles)) in b.hypotheses.iter_mut().zip(&mut self.by_hand).enumerate() {
            let like = model.likelihood(view, &h.hand, &base, id, min);
            let bluff = if h.hand[1] == 0 || opt.bluff == 0. {
                0.
            } else if let Some((incentive, offset, scale)) = informed {
                offset + scale * incentive.prior(&h.hand, opt.bluff)
            } else {
                opt.bluff
            };
            let agreement = peers.get(i);
            let before = agreement.map(|r| (0..FAMILIES).map(|k| r[k] * styles[k]).sum::<f64>());
            let mut q = 0.;
            for k in 0..O / 9 {
                // A missed dragon may have been an intentional warning to a
                // player who could win with it. Preserve the hypothesis.
                let likelihood = if bluff > 0. {
                    (1. - bluff) * like[k] + bluff * f64::from(id == 1)
                } else {
                    like[k]
                };
                let v = likelihood * (1. - opt.noise) + opt.noise * uniform;
                styles[k] *= if opt.power == 1. {
                    v
                } else {
                    v.powf(opt.power)
                };
                q += styles[k];
            }
            let predictive = match (agreement, before) {
                (Some(r), Some(z)) if z > 0. => {
                    (0..FAMILIES).map(|k| r[k] * styles[k]).sum::<f64>() / z
                }
                _ => q,
            };
            h.weight = (h.weight * predictive).max(1e-240);
            for k in 0..O / 9 {
                styles[k] = (1. - opt.forget) * styles[k] / q + opt.forget * prior[k];
            }
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Memory {
    pub history: History,
    /// The last public action was a failed, potentially strategic dragon
    /// declaration immediately before this viewer. This flag is identical
    /// for genuine errors and feints. It contains no true hand information.
    #[serde(default)]
    pub(super) critical_miss: bool,
    #[serde(
        default,
        skip_serializing_if = "super::calibration::Timeline::is_empty"
    )]
    pub(super) timeline: super::calibration::Timeline,
    styles: [Style; 5],
    previous: Option<Observation>,
    #[serde(default, skip_serializing_if = "super::trace::Trace::is_empty")]
    pub(super) trace: super::trace::Trace,
    pub updates: u64,
}

impl Memory {
    pub(super) fn last_view(&self) -> Option<&Observation> {
        self.previous.as_ref()
    }

    /// Integrate the per-hand style distribution over what this viewer knows.
    /// No agent names, game seed, private cards or future moves enter the estimate.
    pub fn style_probabilities(&self, b: &Belief, seat: usize) -> [f64; STYLES] {
        let s = &self.styles[seat];
        if s.by_hand.is_empty() {
            return if s.prior == [0.; FAMILIES] {
                Options::default().prior
            } else {
                coarse(s.prior)
            };
        }
        let mut probabilities = [0.; FAMILIES];
        for (hand, mix) in b.hypotheses.iter().zip(&s.by_hand) {
            for (p, &w) in probabilities.iter_mut().zip(mix) {
                *p += hand.weight * w;
            }
        }
        coarse(probabilities)
    }

    pub fn init(&mut self, o: &Observation) {
        self.history.update(o);
        let mut prev = o.clone();
        prev.events = vec![];
        self.previous = Some(prev);
    }

    pub fn observe(
        &mut self,
        b: &mut Belief,
        o: &Observation,
        model: &Observer,
        opt: Options,
    ) -> Result<(), String> {
        self.observe_recorded(b, o, model, opt, None)
    }

    pub(crate) fn observe_recorded(
        &mut self,
        b: &mut Belief,
        o: &Observation,
        model: &Observer,
        opt: Options,
        record: Option<&mut Vec<crate::belief::Hypothesis>>,
    ) -> Result<(), String> {
        if o.viewer != Some(b.seat) {
            *self = Self::default();
            b.update_supported(o)?;
            self.init(o);
            return Ok(());
        }
        if b.round == o.round && b.sequence == o.sequence {
            return Ok(());
        }
        if b.round == o.round && b.sequence > o.sequence {
            return Err("Out-of-order expert observation".into());
        }
        let complete = self.previous.as_ref().is_some_and(|prev| {
            prev.sequence == b.sequence
                && prev.sequence.checked_add(1) == Some(o.sequence)
                && prev.viewer == o.viewer
                && o.viewer == Some(b.seat)
                && prev.round == o.round
                && prev.players.len() == o.players.len()
                && o.last_transition
                    .as_ref()
                    .is_some_and(|t| t.sequence == o.sequence)
        });
        self.critical_miss = false;
        if !complete {
            self.trace.clear();
            self.timeline = Default::default();
            for s in &mut self.styles {
                s.collapse(b);
                s.reveal_dragon(false);
            }
            b.update_supported(o)?;
            self.init(o);
            return Ok(());
        }
        let before = self.previous.as_ref().unwrap();
        let t = o.last_transition.as_ref().unwrap();
        if t.player == b.seat && before.players.len() == 4 {
            let style = &mut self.styles[(b.seat + 3) % 4];
            if matches!(t.action, Action::Cast { spell: 1 }) {
                style.reveal_dragon(t.success == Some(true));
            } else if o.players[b.seat].hand_count > before.players[b.seat].hand_count {
                // A later draw could have brought the dragon into our hand.
                style.reveal_dragon(false);
            }
        }
        if t.player != b.seat
            && t.player == before.turn
            && before.phase == magician_engine::Phase::Playing
            && matches!(t.action, Action::Stop | Action::Cast { .. })
        {
            let mut view = if model.extra_inputs() == SEQUENTIAL - INPUT {
                View::sequential(before, t.player, &self.history)
            } else if model.extra_inputs() == INFORMED - INPUT {
                View::informed(before, t.player, &self.history)
            } else if model.extra_inputs() > sequence::EXTRA {
                View::rich(before, t.player, &self.history)
            } else if model.extra_inputs() > 0 {
                View::detailed(before, t.player, &self.history)
            } else {
                View::new(before, t.player, &self.history)
            };
            let id = policy::action_id(&t.action);
            if view.legal[id] {
                if before.players.len() == 4
                    && !view.legal[0]
                    && before.last_transition.as_ref().is_some_and(|prev| {
                        prev.sequence == before.sequence
                            && (prev.player + 1) % 4 == t.player
                            && prev.action == Action::Cast { spell: 1 }
                            && prev.success == Some(false)
                    })
                    && before.players[t.player]
                        .hand
                        .as_ref()
                        .is_some_and(|v| v.contains(&1))
                {
                    // The unique dragon has been in the listener's hand
                    // throughout. Even a third party can observe this feint.
                    let style = &mut self.styles[t.player];
                    style.heard = style.heard.saturating_add(1);
                    style.resisted = style.resisted.saturating_add(u32::from(id == 1));
                }
                let mut effective = opt;
                effective.bluff = 0.;
                let next = (t.player + 1) % before.players.len();
                if !view.legal[0]
                    && super::signal::critical(before, t.player, next)
                    && next == b.seat
                    && b.unseen[1] > 0
                {
                    self.critical_miss = id == 1 && t.success == Some(false);
                    if opt.bluff > 0. {
                        let style = &mut self.styles[t.player];
                        if opt.contextual {
                            view.incentive = Some(super::signal::Incentive::new(before));
                            effective.bluff = opt.bluff;
                        } else {
                            effective.bluff = style.bluff_rate(opt.bluff);
                        }
                        style.dragon_probe = Some(id == 1);
                    }
                }
                let min = before.minimum as usize;
                let snapshot =
                    (opt.timeline && before.players.len() == 4 && opt.power > 0.).then(|| {
                        super::calibration::Odds::capture(
                            b,
                            self.style_probabilities(b, t.player)[6],
                        )
                    });
                let peers = if effective.shared > 0.
                    && before.players.len() == 4
                    && matches!(model.0, Core::Signals(_))
                {
                    let mut others = (0..4).filter(|&k| k != b.seat && k != t.player);
                    let first = &self.styles[others.next().unwrap()];
                    let second = &self.styles[others.next().unwrap()];
                    let p = initial(effective, SIGNALS);
                    (0..b.hypotheses.len())
                        .map(|i| {
                            alignment(&p, first.row(i, &p), second.row(i, &p), effective.shared)
                        })
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                let style = &mut self.styles[t.player];
                match &model.0 {
                    Core::Regular(m) => style.evidence(b, &view, m, effective, (id, min), &peers),
                    Core::Large(m) => style.evidence(b, &view, m, effective, (id, min), &peers),
                    Core::Refined(m) => style.evidence(b, &view, m, effective, (id, min), &peers),
                    Core::Signals(m) => style.evidence(b, &view, m, effective, (id, min), &peers),
                }
                if let Some(out) = record {
                    // Before normalization or conditioning on refill faces.
                    // The teaching view can recover exact choice likelihoods.
                    out.clone_from(&b.hypotheses);
                }
                if let Some(snapshot) = snapshot {
                    self.timeline.push(
                        snapshot,
                        b,
                        before,
                        !view.legal[0],
                        id,
                        t.success == Some(true),
                    );
                }
                self.updates += 1;
            }
        }
        let prior = b.clone();
        b.update_supported(o)?;
        if prior.resets != b.resets {
            for s in &mut self.styles {
                s.collapse(&prior);
            }
        } else if b.hand_count > prior.hand_count {
            // A refill after a miss excludes all parents containing that spell.
            let absent = match t.action {
                Action::Cast { spell } if t.success == Some(false) => Some(spell as usize),
                _ => None,
            };
            self.refill(&prior, b, absent);
        } else if prior.hypotheses.len() != b.hypotheses.len() {
            let played = match t.action {
                Action::Cast { spell } if t.player == b.seat && t.success == Some(true) => {
                    Some(spell as usize)
                }
                _ => None,
            };
            // A filter or a successful cast preserves lexicographic order.
            let mut parent = 0;
            for (i, h) in b.hypotheses.iter().enumerate() {
                let mut expected = h.hand;
                if let Some(s) = played {
                    expected[s] += 1;
                }
                while prior.hypotheses[parent].hand != expected {
                    parent += 1;
                }
                for seat in &mut self.styles {
                    if !seat.by_hand.is_empty() {
                        seat.by_hand[i] = seat.by_hand[parent];
                    }
                }
                parent += 1;
            }
            for seat in &mut self.styles {
                seat.by_hand.truncate(b.hypotheses.len());
            }
        }
        if !opt.joint {
            for s in &mut self.styles {
                s.collapse(b);
            }
        }
        if opt.recall && o.players.len() == 4 && o.result.is_none() {
            self.trace.push(self.previous.as_ref().unwrap(), &prior, b);
        } else {
            self.trace.clear();
        }
        self.init(o);
        Ok(())
    }

    /// Estimated probability of a style that pays little attention to calls.
    /// Use a small default until the player has made an observable choice.
    pub(super) fn ignores_calls(&self, b: &Belief, seat: usize) -> f64 {
        let style = &self.styles[seat];
        let quiet = |r: &Mixture| r[2] + r[3] + r[4] + r[7];
        let p = if style.by_hand.is_empty() {
            quiet(&style.prior)
        } else {
            b.hypotheses
                .iter()
                .zip(&style.by_hand)
                .map(|(h, row)| h.weight * quiet(row))
                .sum()
        };
        p.clamp(0.125, 1.)
    }

    pub(super) fn skeptical(&self, seat: usize) -> f64 {
        let s = &self.styles[seat];
        (0.70 + f64::from(s.resisted)) / (2. + f64::from(s.heard))
    }

    // A new hand is a mixture over all possible pre-draw hands. Propagate
    // conditional style probabilities through the same hypergeometric kernel.
    fn refill(&mut self, old: &Belief, new: &Belief, absent: Option<usize>) {
        let mut rows: [Vec<Mixture>; 5] = Default::default();
        if !self.styles.iter().any(|s| !s.by_hand.is_empty()) {
            return;
        }
        for child in &new.hypotheses {
            let mut q = [[0.; FAMILIES]; 5];
            let mut total = 0.;
            'parent: for (i, p) in old.hypotheses.iter().enumerate() {
                if absent.is_some_and(|s| p.hand[s] != 0) {
                    continue;
                }
                let mut mass = p.weight;
                for s in 1..=8 {
                    if child.hand[s] < p.hand[s] {
                        continue 'parent;
                    }
                    if child.hand[s] > p.hand[s] {
                        mass *= choose(old.unseen[s] - p.hand[s], child.hand[s] - p.hand[s]);
                    }
                }
                total += mass;
                for (j, style) in self.styles.iter().enumerate() {
                    if !style.by_hand.is_empty() {
                        for k in 0..FAMILIES {
                            q[j][k] += style.by_hand[i][k] * mass;
                        }
                    }
                }
            }
            debug_assert!(total > 0.);
            for (j, style) in self.styles.iter().enumerate() {
                if !style.by_hand.is_empty() {
                    rows[j].push(if total > 0. {
                        q[j].map(|v| v / total)
                    } else {
                        style.prior
                    });
                }
            }
        }
        for (style, row) in self.styles.iter_mut().zip(rows) {
            style.by_hand = row;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::Game;

    #[test]
    fn shared_families_need_some_evidence() {
        let p = initial(Options::default(), SIGNALS);
        let no_evidence = alignment(&p, &p, &p, 0.65);
        assert!(no_evidence.into_iter().all(|v| (v - 1.).abs() < 1e-12));
        let mut a = [0.; FAMILIES];
        a[10] = 1.;
        let mut b = [0.; FAMILIES];
        b[1] = 1.;
        assert_eq!(alignment(&p, &a, &b, 0.), [1.; FAMILIES]);
        let same = alignment(&p, &a, &a, 0.65);
        let different = alignment(&p, &a, &b, 0.65);
        assert_eq!(different, alignment(&p, &b, &a, 0.65));
        assert!(same[10] > different[10] && different[10] > different[9]);
        assert!(different[9] >= 0.35);
    }

    #[test]
    fn more_detailed_styles_preserve_the_same_search_mass() {
        for exposure in [0., 0.1, 0.5, 1., 1.5, 2.] {
            let opts = Options {
                exposure,
                ..Default::default()
            };
            for size in [OUTPUT, REFINED, SIGNALS] {
                let mixture = initial(opts, size);
                assert!(mixture[size / 9..].iter().all(|v| *v == 0.));
                if size == SIGNALS {
                    let hiding =
                        (0.35 * exposure.min(1.) + 0.45 * (exposure - 1.).max(0.)) * opts.prior[6];
                    assert!((mixture[10] + mixture[11] - hiding).abs() < 1e-12);
                }
                for (before, after) in opts.prior.into_iter().zip(coarse(mixture)) {
                    assert!((before - after).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn only_a_confirmed_dragon_before_a_refill_trains_the_guard() {
        let opt = Options {
            bluff: 0.25,
            ..Default::default()
        };
        let observer = super::super::opponent_model(4);
        // The viewer is the next seat. Its opponent cannot possibly have
        // that dragon but we prove it only by casting the spell ourselves.
        let base = (1..1000)
            .map(|seed| Game::new(4, seed, 0).unwrap())
            .find(|g| {
                g.players[1].hand[1] > 0 && g.players[1].hand[3] > 0 && g.players[0].hand[8] == 0
            })
            .unwrap();
        for (spell, draw) in [(1, false), (8, false), (1, true)] {
            let mut g = base.clone();
            g.players[1].score = 5;
            g.players[2].hp = 1;
            let mut m = Memory::default();
            let o = g.observe(Some(1));
            let mut b = Belief::new(&o).unwrap();
            m.init(&o);
            g.step(0, Action::Cast { spell }).unwrap();
            let o = g.observe(Some(1));
            m.observe(&mut b, &o, observer, opt).unwrap();
            m.observe(&mut b, &o, observer, opt).unwrap();
            assert_eq!(m.styles[0].dragon_probe, Some(spell == 1));
            assert_eq!(m.styles[0].dragon_chances, 0);
            if draw {
                g.step(1, Action::Cast { spell: 3 }).unwrap();
                m.observe(&mut b, &g.observe(Some(1)), observer, opt)
                    .unwrap();
                g.step(1, Action::Stop).unwrap();
            } else {
                g.step(1, Action::Cast { spell: 1 }).unwrap();
            }
            let mut copy: Memory =
                serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
            copy.observe(&mut b, &g.observe(Some(1)), observer, opt)
                .unwrap();
            let style = &copy.styles[0];
            assert_eq!(style.dragon_probe, None);
            assert_eq!(style.dragon_chances, u32::from(!draw));
            assert_eq!(style.dragon_calls, u32::from(!draw && spell == 1));
            let rate = style.bluff_rate(opt.bluff);
            if draw {
                assert_eq!(rate, opt.bluff);
            } else if spell == 1 {
                assert!(rate > opt.bluff);
            } else {
                assert!(rate < opt.bluff);
            }
        }
    }
}

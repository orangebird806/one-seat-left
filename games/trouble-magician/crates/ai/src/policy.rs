use crate::{
    belief::{Belief, legacy_choose as choose, unseen},
    rng::Rng,
};
use magician_engine::{Action, Game, Observation, Phase};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Weights {
    pub damage: f64,
    pub healing: f64,
    pub secret: f64,
    pub risk: f64,
    pub clear: f64,
    pub continuation: f64,
    /// Optional behavioral evidence. Zero preserves every earlier policy.
    pub behavior: f64,
    /// Optional next-turn survival evaluation, used only by new planners.
    pub foresight: f64,
}
impl Default for Weights {
    fn default() -> Self {
        Self {
            damage: 1.0,
            healing: 1.0,
            secret: 1.0,
            risk: 1.0,
            clear: 1.0,
            continuation: 0.8,
            behavior: 0.0,
            foresight: 0.0,
        }
    }
}

pub fn prior(o: &Observation) -> [f64; 9] {
    let Some(me) = o.viewer else { return [0.0; 9] };
    let Ok(u) = unseen(o, me) else {
        return [0.0; 9];
    };
    let n = u.iter().sum();
    let k = o.players[me].hand_count;
    let mut p = [0.0; 9];
    let denom = choose(n, k);
    for s in 1..=8 {
        p[s] = if denom > 0.0 {
            1.0 - choose(n - u[s], k) / denom
        } else {
            0.0
        };
    }
    p
}
pub fn tactical_values(o: &Observation, p: &[f64; 9]) -> Vec<(Action, f64)> {
    tactical_values_with(o, p, &Weights::default())
}
pub fn tactical_values_with(o: &Observation, p: &[f64; 9], w: &Weights) -> Vec<(Action, f64)> {
    let me = o.viewer.unwrap();
    let own = &o.players[me];
    let n = o.players.len();
    let left = (me + 1) % n;
    let right = (me + n - 1) % n;
    let mut values = vec![];
    for action in &o.legal_actions {
        let v = match *action {
            Action::Stop => 0.0,
            Action::TakeSecret { .. } | Action::NextRound => 0.0,
            Action::Cast { spell } => {
                let chance = p[spell as usize];
                let mut hit = 0.0;
                let mut kill = 0.0;
                for (i, target) in o.players.iter().enumerate() {
                    if i == me {
                        continue;
                    }
                    let targeted = match spell {
                        1 | 2 => true,
                        5 => i == left || i == right,
                        6 => i == left,
                        7 => i == right,
                        _ => false,
                    };
                    if targeted {
                        let damage: f64 = if spell == 1 { 2.0 } else { 1.0 };
                        let threat = 1.0 + 0.10 * target.score.min(8) as f64;
                        hit += 0.24 * damage.min(target.hp as f64) * threat;
                        let lethal = if spell == 1 {
                            (4.0 - target.hp as f64).clamp(0.0, 3.0) / 3.0
                        } else if target.hp == 1 {
                            1.0
                        } else {
                            0.0
                        };
                        kill = 1.0 - (1.0 - kill) * (1.0 - lethal);
                    }
                }
                let heal: f64 = match spell {
                    2 | 8 => 1.0,
                    3 => 2.0,
                    _ => 0.0,
                };
                let heal_value =
                    heal.min((6 - own.hp) as f64) * (0.14 + 0.85 / (own.hp.max(1) as f64));
                let secret = if spell == 4 && !o.secret_slots.is_empty() {
                    0.85
                } else {
                    0.0
                };
                let clear = if own.hand_count == 1 {
                    3.6 + own.secret_count as f64
                } else {
                    0.0
                };
                let reward = if clear > 0.0 {
                    clear * w.clear + secret * w.secret
                } else {
                    hit * w.damage
                        + heal_value * w.healing
                        + secret * w.secret
                        + kill * (2.8 + own.secret_count as f64)
                        + 0.24
                        + 0.18 * (8 - spell) as f64 / 7.0
                };
                let fail = if spell == 1 { 2.0 } else { 1.0 };
                let lethal_fail = if spell == 1 {
                    (4.0 - own.hp as f64).clamp(0.0, 3.0) / 3.0
                } else if own.hp == 1 {
                    1.0
                } else {
                    0.0
                };
                let risk = fail * (0.35 + 0.65 / (own.hp.max(1) as f64))
                    + lethal_fail * (2.3 + own.secret_count as f64);
                chance * reward - (1.0 - chance) * risk * w.risk
            }
        };
        values.push((action.clone(), v));
    }
    values
}
pub fn greedy(o: &Observation, p: &[f64; 9]) -> Action {
    tactical_values(o, p)
        .into_iter()
        .max_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| action_id(&b.0).cmp(&action_id(&a.0)))
        })
        .unwrap()
        .0
}
pub fn action_id(a: &Action) -> usize {
    match a {
        Action::Cast { spell } => *spell as usize,
        Action::Stop => 0,
        Action::TakeSecret { index } => 9 + index,
        Action::NextRound => 13,
    }
}

pub fn determinize(o: &Observation, b: &Belief, rng: &mut Rng) -> Result<Game, String> {
    o.viewer.ok_or("Missing viewer")?;
    let hand = b.sample(rng);
    from_hand(o, b, hand, rng)
}

pub(crate) fn from_hand(
    o: &Observation,
    b: &Belief,
    hand: crate::belief::Hand,
    rng: &mut Rng,
) -> Result<Game, String> {
    let me = o.viewer.ok_or("Missing viewer")?;
    let mut bag = vec![];
    for (s, &c) in b.unseen.iter().enumerate().skip(1) {
        for _ in 0..c.saturating_sub(hand[s]) {
            bag.push(s as u8);
        }
    }
    rng.shuffle(&mut bag);
    let mut players = vec![];
    for (i, p) in o.players.iter().enumerate() {
        let mut h = [0; 9];
        if i == me {
            h = hand;
        } else {
            for &s in p.hand.as_ref().ok_or("Missing opponent hand")? {
                h[s as usize] += 1;
            }
        }
        let mut secrets = if i == me {
            p.secrets.clone().unwrap_or_default()
        } else {
            vec![]
        };
        if i != me {
            for _ in 0..p.secret_count {
                secrets.push(bag.pop().ok_or("Not enough hidden stones")?);
            }
        }
        players.push(magician_engine::Player {
            hp: p.hp,
            score: p.score,
            hand: h,
            secrets,
        });
    }
    let mut secret_pool = [None; 4];
    for &slot in &o.secret_slots {
        if slot >= 4 {
            return Err("Invalid secret slot".into());
        }
        secret_pool[slot] = Some(bag.pop().ok_or("Not enough secrets")?);
    }
    if bag.len() != o.deck_count {
        return Err("Inconsistent hidden inventory".into());
    }
    Ok(Game {
        players,
        phase: o.phase.clone(),
        turn: o.turn,
        round: o.round,
        minimum: o.minimum,
        cast_count: if o.phase == Phase::ChooseSecret || o.legal_actions.contains(&Action::Stop) {
            1
        } else {
            0
        },
        board: o.board,
        deck: bag,
        secret_pool,
        result: o.result.clone(),
        winners: o.winners.clone(),
        events: vec![],
        rng: rng.next(),
        record_events: false,
        sequence: o.sequence,
        last_transition: o.last_transition.clone(),
    })
}
pub fn outcome(g: &Game) -> [f64; 5] {
    let mut v = [0.0; 5];
    if g.phase == Phase::Finished {
        for &i in &g.winners {
            v[i] = 1.0 / g.winners.len() as f64;
        }
        return v;
    }
    let max = g.players.iter().map(|p| p.score).max().unwrap_or(0) as f64;
    let mut sum = 0.0;
    for (i, p) in g.players.iter().enumerate() {
        let live = if matches!(g.phase, Phase::Playing | Phase::ChooseSecret) {
            0.16 * p.hp as f64 + 0.35 * p.secrets.len() as f64 - 0.08 * g.hand_count(i) as f64
        } else {
            0.0
        };
        v[i] = ((p.score as f64 - max + live) / 1.8).exp();
        sum += v[i];
    }
    for x in &mut v {
        *x /= sum;
    }
    v
}

/// Rollout decisions only see the acting player's observation, never their sampled own hand.
pub fn rollout(mut g: Game) -> [f64; 5] {
    // Fast physical-evidence rollout; full exact posteriors remain at the real decision root.
    let mut absent = [[false; 9]; 5];
    for _ in 0..160 {
        if matches!(g.phase, Phase::RoundEnd | Phase::Finished) {
            break;
        }
        let actor = g.turn;
        let o = g.observe(Some(actor));
        let mut p = prior(&o);
        if let Ok(mut u) = unseen(&o, actor) {
            for s in 1..=8 {
                if absent[actor][s] {
                    u[s] = 0;
                }
            }
            let n = u.iter().sum();
            let k = o.players[actor].hand_count;
            let denom = choose(n, k);
            if denom > 0.0 {
                for s in 1..=8 {
                    p[s] = 1.0 - choose(n - u[s], k) / denom;
                }
            }
        }
        let action = greedy(&o, &p);
        let before = g.hand_count(actor);
        g.step(actor, action.clone()).unwrap();
        let t = g.last_transition.as_ref().unwrap();
        if let Action::Cast { spell } = action
            && t.success == Some(false)
        {
            absent[actor][spell as usize] = true;
        }
        if g.hand_count(actor) > before {
            absent[actor] = [false; 9];
        }
    }
    outcome(&g)
}
pub fn rollout_exact(mut g: Game, mut memories: Vec<Belief>) -> [f64; 5] {
    for _ in 0..160 {
        if matches!(g.phase, Phase::RoundEnd | Phase::Finished) {
            break;
        }
        let actor = g.turn;
        let view = g.observe(Some(actor));
        let action = greedy(&view, &memories[actor].probabilities());
        g.step(actor, action).unwrap();
        for (i, b) in memories.iter_mut().enumerate() {
            b.update(&g.observe(Some(i))).unwrap();
        }
    }
    outcome(&g)
}

/// A graded memory policy, still stopping after a successful cast. Interpolate
/// the current visible-bag chance with the full physical evidence posterior.
pub fn memory(o: &Observation, posterior: &[f64; 9], percent: u8) -> Action {
    if o.legal_actions.contains(&Action::Stop) {
        return Action::Stop;
    }
    let raw = prior(o);
    let p = |i: usize| raw[i] + f64::from(percent) / 100. * (posterior[i] - raw[i]);
    let spell = o
        .legal_actions
        .iter()
        .filter_map(|a| match a {
            Action::Cast { spell } => Some(*spell),
            _ => None,
        })
        .max_by(|&i, &j| p(i as usize).total_cmp(&p(j as usize)))
        .unwrap();
    Action::Cast { spell }
}

/// Blend confidence with tactical payoffs. Stopping is risk-free, so its
/// confidence term is 1. The tactical component also values securing a kill.
pub fn blend(o: &Observation, chance: &[f64; 9], percent: u8) -> Action {
    blend_tenths(o, chance, u16::from(percent) * 10)
}

pub(crate) fn blend_tenths(o: &Observation, chance: &[f64; 9], tenths: u16) -> Action {
    let alpha = f64::from(tenths) / 1000.;
    let mut best = if o.legal_actions.contains(&Action::Stop) {
        1. - alpha
    } else {
        f64::NEG_INFINITY
    };
    let mut action = Action::Stop;
    for (a, value) in tactical_values(o, chance) {
        if let Action::Cast { spell } = a {
            let x = (1. - alpha) * chance[spell as usize] + alpha * value;
            if x > best {
                best = x;
                action = a;
            }
        }
    }
    action
}

/// Break near-ties only when the benefit justifies departing from the most
/// likely spell (or stopping). At 100 this reduces to the 1% tactical blend.
pub fn careful(o: &Observation, posterior: &[f64; 9], amount: u8) -> Action {
    let safe = memory(o, posterior, 100);
    let threshold = 0.04 * (1. - f64::from(amount) / 100.).powi(3);
    let mut bonus = 0.;
    let mut best = f64::NEG_INFINITY;
    let mut choice = safe.clone();
    for (a, value) in tactical_values(o, posterior) {
        let p = if let Action::Cast { spell } = a {
            posterior[spell as usize]
        } else {
            1.
        };
        let score = 0.99 * p + 0.01 * value;
        if a == safe {
            bonus = score + threshold;
        }
        if score > best {
            best = score;
            choice = a;
        }
    }
    if best > bonus { choice } else { safe }
}

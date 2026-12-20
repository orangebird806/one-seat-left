//! Public information only. The frozen expert's derived belief/prior is an explicit hybrid input.
use crate::{Agent, Decision, policy::action_id};
use magician_engine::{Action, Observation, Phase};
use serde::{Deserialize, Serialize};
pub const INPUT: usize = 256;
pub const ACTIONS: usize = 14;
pub const SCHEMA: &str = "public-belief-256-v1";
#[derive(Clone, Serialize, Deserialize)]
pub struct Features {
    pub x: Vec<f32>,
    pub base: [f32; ACTIONS],
    pub mask: [u8; ACTIONS],
    pub teacher: usize,
}
impl Features {
    pub fn validate(&self) -> Result<(), String> {
        if self.x.len() != INPUT
            || self.x.iter().any(|x| !x.is_finite() || x.abs() > 2.)
            || self.mask.iter().any(|&m| m > 1)
            || !self.mask.contains(&1)
            || self.base.iter().any(|x| !x.is_finite())
            || self.teacher >= ACTIONS
            || self.mask[self.teacher] == 0
        {
            return Err("Invalid public feature frame".into());
        }
        Ok(())
    }
}
pub fn action(id: usize) -> Option<Action> {
    Some(match id {
        0 => Action::Stop,
        1..=8 => Action::Cast { spell: id as u8 },
        9..=12 => Action::TakeSecret { index: id - 9 },
        13 => Action::NextRound,
        _ => return None,
    })
}
fn onehot(out: &mut Vec<f32>, value: usize, size: usize) {
    for i in 0..size {
        out.push(f32::from(i == value));
    }
}
pub fn encode(o: &Observation, a: &Agent, d: &Decision) -> Features {
    let me = o.viewer.unwrap();
    let n = o.players.len();
    let b = a.belief.as_ref().unwrap();
    let mut mask = [0; ACTIONS];
    let mut base = [-1.0e9; ACTIONS];
    for (rank, act) in o.legal_actions.iter().enumerate() {
        let id = action_id(act);
        mask[id] = 1;
        let value = d
            .estimates
            .iter()
            .find(|e| e.action == *act)
            .map(|e| e.value)
            .unwrap_or(0.0);
        base[id] = (value * 2.0).clamp(-16., 16.) as f32 + rank as f32 * 1.0e-6;
    }
    let teacher = action_id(&d.action);
    if o.phase == Phase::ChooseSecret {
        base[teacher] += 0.01;
    }
    let mut x = vec![
        n as f32 / 5.,
        o.round.min(20) as f32 / 20.,
        o.minimum as f32 / 8.,
        o.deck_count as f32 / 36.,
        o.secret_slots.len() as f32 / 4.,
        f32::from(o.legal_actions.contains(&Action::Stop)),
    ];
    onehot(&mut x, n - 2, 4);
    onehot(
        &mut x,
        match o.phase {
            Phase::Playing => 0,
            Phase::ChooseSecret => 1,
            Phase::RoundEnd => 2,
            Phase::Finished => 3,
        },
        4,
    );
    for relative in 0..5 {
        if relative >= n {
            x.extend([0.; 13]);
            continue;
        }
        let i = (me + relative) % n;
        let p = &o.players[i];
        x.extend([
            1.,
            p.hp as f32 / 6.,
            p.score.min(12) as f32 / 12.,
            p.hand_count as f32 / 5.,
            p.secret_count as f32 / 4.,
        ]);
        let mut counts = [0.; 8];
        if i != me {
            for &s in p.hand.as_deref().unwrap_or_default() {
                counts[s as usize - 1] += 1. / 8.;
            }
        }
        x.extend(counts);
    }
    let mut secrets = [0.; 8];
    for &s in o.players[me].secrets.as_deref().unwrap_or_default() {
        secrets[s as usize - 1] += 0.25;
    }
    x.extend(secrets);
    for (s, &count) in o.board.iter().enumerate().skip(1) {
        x.push(count as f32 / s as f32);
    }
    let prob = b.probabilities();
    x.extend(prob.iter().skip(1).map(|&v| v as f32));
    let mut mean = [0.; 9];
    let mut second = [0.; 9];
    let mut joint = [[0.; 9]; 9];
    let mut entropy = 0.;
    for h in &b.hypotheses {
        entropy -= h.weight * h.weight.max(1e-30).ln();
        for s in 1..=8 {
            let count = h.hand[s] as f64;
            mean[s] += h.weight * count;
            second[s] += h.weight * count * count;
            for t in s + 1..=8 {
                if count > 0. && h.hand[t] > 0 {
                    joint[s][t] += h.weight;
                }
            }
        }
    }
    x.extend(mean.iter().skip(1).map(|&v| (v / 5.) as f32));
    x.extend((1..=8).map(|s| ((second[s] - mean[s] * mean[s]).max(0.) / 25.) as f32));
    x.extend([
        (entropy / 792f64.ln()) as f32,
        b.hypotheses.len() as f32 / 792.,
    ]);
    x.extend(mask.map(|m| m as f32));
    x.extend((0..ACTIONS).map(|i| if mask[i] > 0 { base[i] / 16. } else { 0. }));
    onehot(&mut x, teacher, ACTIONS);
    for relative in 0..5 {
        let i = (me + relative) % n;
        if relative < n {
            x.extend(a.opponent_model.styles[i].map(|p| p as f32));
        } else {
            x.extend([0.; 3]);
        }
    }
    let t = o.last_transition.as_ref();
    onehot(&mut x, t.map(|t| action_id(&t.action)).unwrap_or(99), 14);
    onehot(&mut x, t.map(|t| (t.player + n - me) % n).unwrap_or(99), 5);
    onehot(
        &mut x,
        t.and_then(|t| t.success)
            .map(|s| if s { 1 } else { 2 })
            .unwrap_or(0),
        3,
    );
    onehot(&mut x, o.players[me].hp as usize, 7);
    onehot(&mut x, o.players[me].hand_count as usize, 6);
    onehot(&mut x, o.players[me].score.min(11) as usize, 12);
    for (s, row) in joint.iter().enumerate().skip(1) {
        x.extend(row[s + 1..].iter().map(|&v| v as f32));
    }
    assert_eq!(x.len(), 253);
    x.resize(INPUT, 0.);
    Features {
        x,
        base,
        mask,
        teacher,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use magician_engine::Game;
    #[test]
    fn same_visible_information_produces_same_features() {
        let g = Game::new(4, 7, 0).unwrap();
        let mut hidden = g.clone();
        hidden.rng = 999;
        hidden.deck.reverse();
        let old = hidden.players[0].hand.iter().position(|&n| n > 0).unwrap();
        let new = hidden.deck[0] as usize;
        hidden.players[0].hand[old] -= 1;
        hidden.players[0].hand[new] += 1;
        hidden.deck[0] = old as u8;
        let mut a = crate::neural::base_agent(12);
        let d = a.decide(&g.observe(Some(0))).unwrap();
        let x = encode(&g.observe(Some(0)), &a, &d);
        let y = encode(&hidden.observe(Some(0)), &a, &d);
        assert_eq!(x.x, y.x);
        assert_eq!(x.base, y.base);
        assert_eq!(x.x.len(), INPUT);
        assert!(x.x.iter().all(|v| v.is_finite()));
    }
}

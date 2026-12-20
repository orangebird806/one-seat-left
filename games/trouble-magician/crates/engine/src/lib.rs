//! Authoritative standard rules. Internal state is privileged; expose only `observe` to players.
use serde::{Deserialize, Serialize};

pub const RULESET: &str = "standard-1";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Cast { spell: u8 },
    Stop,
    TakeSecret { index: usize },
    NextRound,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Playing,
    ChooseSecret,
    RoundEnd,
    Finished,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub hp: u8,
    pub score: u32,
    pub hand: [u8; 9],
    pub secrets: Vec<u8>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoundResult {
    pub reason: String,
    pub winner: Option<usize>,
    pub gains: Vec<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub round: u32,
    pub player: usize,
    pub kind: String,
    pub spell: Option<u8>,
    pub die: Option<u8>,
    /// Public HP changes caused by this cast, before empty-hand scoring.
    /// Absent on non-casts and on events saved by older servers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hp_changes: Vec<i8>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    #[serde(default)]
    pub sequence: u64,
    #[serde(default)]
    pub last_transition: Option<Transition>,
    pub players: Vec<Player>,
    pub phase: Phase,
    pub turn: usize,
    pub round: u32,
    pub minimum: u8,
    pub cast_count: u8,
    pub board: [u8; 9],
    pub deck: Vec<u8>,
    pub secret_pool: [Option<u8>; 4],
    pub result: Option<RoundResult>,
    pub winners: Vec<usize>,
    pub events: Vec<Event>,
    pub rng: u64,
    pub record_events: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerView {
    pub hp: u8,
    pub score: u32,
    pub hand_count: u8,
    pub hand: Option<Vec<u8>>,
    pub secret_count: usize,
    pub secrets: Option<Vec<u8>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Observation {
    #[serde(default)]
    pub sequence: u64,
    #[serde(default)]
    pub last_transition: Option<Transition>,
    pub ruleset: String,
    pub players: Vec<PlayerView>,
    pub viewer: Option<usize>,
    pub phase: Phase,
    pub turn: usize,
    pub round: u32,
    pub minimum: u8,
    pub board: [u8; 9],
    pub deck_count: usize,
    pub secret_slots: Vec<usize>,
    pub legal_actions: Vec<Action>,
    pub result: Option<RoundResult>,
    pub winners: Vec<usize>,
    pub events: Vec<Event>,
}
/// Reliable public transition metadata, independent of the optional/truncated display log.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transition {
    pub sequence: u64,
    pub player: usize,
    pub action: Action,
    pub success: Option<bool>,
}
impl Game {
    pub fn new(count: usize, seed: u64, first: usize) -> Result<Self, String> {
        if !(2..=5).contains(&count) || first >= count {
            return Err("参赛人数须为 2～5，起始座位必须有效".into());
        }
        let mut game = Self {
            sequence: 0,
            last_transition: None,
            players: (0..count)
                .map(|_| Player {
                    hp: 6,
                    score: 0,
                    hand: [0; 9],
                    secrets: vec![],
                })
                .collect(),
            phase: Phase::Playing,
            turn: first,
            round: 0,
            minimum: 1,
            cast_count: 0,
            board: [0; 9],
            deck: vec![],
            secret_pool: [None; 4],
            result: None,
            winners: vec![],
            events: vec![],
            rng: seed,
            record_events: true,
        };
        game.deal();
        Ok(game)
    }
    // SplitMix64: tiny, reproducible research RNG, independent of OS/platform.
    fn random(&mut self, bound: u64) -> u64 {
        let threshold = bound.wrapping_neg() % bound;
        loop {
            self.rng = self.rng.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = self.rng;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^= z >> 31;
            if z >= threshold {
                return z % bound;
            }
        }
    }
    fn deal(&mut self) {
        self.round += 1;
        self.phase = Phase::Playing;
        self.minimum = 1;
        self.cast_count = 0;
        self.board = [0; 9];
        self.result = None;
        self.deck.clear();
        for spell in 1..=8 {
            for _ in 0..spell {
                self.deck.push(spell);
            }
        }
        for i in (1..self.deck.len()).rev() {
            let j = self.random((i + 1) as u64) as usize;
            self.deck.swap(i, j);
        }
        for p in &mut self.players {
            p.hp = 6;
            p.hand = [0; 9];
            p.secrets.clear();
            for _ in 0..5 {
                p.hand[self.deck.pop().unwrap() as usize] += 1;
            }
        }
        let removed = match self.players.len() {
            2 => 12,
            3 => 6,
            _ => 0,
        };
        for _ in 0..removed {
            self.board[self.deck.pop().unwrap() as usize] += 1;
        }
        for i in 0..4 {
            self.secret_pool[i] = self.deck.pop();
        }
        self.log("round_start", None, None);
    }
    fn log(&mut self, kind: &str, spell: Option<u8>, die: Option<u8>) {
        if !self.record_events {
            return;
        }
        if self.events.len() >= 100 {
            self.events.drain(..25);
        }
        self.events.push(Event {
            round: self.round,
            player: self.turn,
            kind: kind.into(),
            spell,
            die,
            hp_changes: vec![],
        });
    }
    fn log_cast(&mut self, kind: &str, spell: u8, die: Option<u8>, mut before: Vec<i8>) {
        if !self.record_events {
            return;
        }
        for (delta, player) in before.iter_mut().zip(&self.players) {
            *delta = player.hp as i8 - *delta;
        }
        self.log(kind, Some(spell), die);
        self.events.last_mut().unwrap().hp_changes = before;
    }
    pub fn hand_count(&self, seat: usize) -> u8 {
        self.players[seat].hand.iter().sum()
    }
    pub fn legal_actions(&self, seat: usize) -> Vec<Action> {
        if seat >= self.players.len() {
            return vec![];
        }
        if self.phase == Phase::RoundEnd {
            return vec![Action::NextRound];
        }
        if self.turn != seat {
            return vec![];
        }
        match self.phase {
            Phase::Playing => {
                let mut a: Vec<_> = (self.minimum..=8)
                    .map(|spell| Action::Cast { spell })
                    .collect();
                if self.cast_count > 0 {
                    a.push(Action::Stop);
                }
                a
            }
            Phase::ChooseSecret => self
                .secret_pool
                .iter()
                .enumerate()
                .filter_map(|(index, s)| s.map(|_| Action::TakeSecret { index }))
                .collect(),
            _ => vec![],
        }
    }
    pub fn observe(&self, viewer: Option<usize>) -> Observation {
        self.observe_inner(viewer, false, false)
    }
    /// Player view that additionally reveals the viewer's own hand. Callers
    /// must only use this for human seats at round end or after the game is
    /// finished; AI clients keep the normal `observe` view so their policy
    /// input never gains privileged information.
    pub fn observe_with_own_hand(&self, viewer: usize) -> Observation {
        self.observe_inner(Some(viewer), false, true)
    }
    /// Spectator view that reveals every hand. Callers must only use this for
    /// rooms where no human information can leak (for example, all built-in AI).
    pub fn observe_all_hands(&self) -> Observation {
        self.observe_inner(None, true, false)
    }
    fn observe_inner(
        &self,
        viewer: Option<usize>,
        reveal_all_hands: bool,
        reveal_own_hand: bool,
    ) -> Observation {
        let viewer = viewer.filter(|&s| s < self.players.len());
        Observation {
            sequence: self.sequence,
            last_transition: self.last_transition.clone(),
            ruleset: RULESET.into(),
            players: self
                .players
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let reveal = reveal_all_hands
                        || viewer.is_some_and(|v| v != i)
                        || (reveal_own_hand && viewer == Some(i));
                    PlayerView {
                        hp: p.hp,
                        score: p.score,
                        hand_count: self.hand_count(i),
                        // Players see every other hand; their own only through
                        // the explicit finished-game view. Spectators normally
                        // see no hands, except the all-AI exhibition view.
                        hand: reveal.then(|| {
                            (1..=8)
                                .flat_map(|s| std::iter::repeat_n(s as u8, p.hand[s] as usize))
                                .collect()
                        }),
                        secret_count: p.secrets.len(),
                        secrets: viewer.filter(|&v| v == i).map(|_| p.secrets.clone()),
                    }
                })
                .collect(),
            viewer,
            phase: self.phase.clone(),
            turn: self.turn,
            round: self.round,
            minimum: self.minimum,
            board: self.board,
            deck_count: self.deck.len(),
            secret_slots: self
                .secret_pool
                .iter()
                .enumerate()
                .filter_map(|(i, s)| s.map(|_| i))
                .collect(),
            legal_actions: viewer.map(|s| self.legal_actions(s)).unwrap_or_default(),
            result: self.result.clone(),
            winners: self.winners.clone(),
            events: self.events.clone(),
        }
    }
    pub fn step(&mut self, seat: usize, action: Action) -> Result<(), String> {
        let success = match &action {
            Action::Cast { spell } => self
                .players
                .get(seat)
                .and_then(|p| p.hand.get(*spell as usize))
                .map(|&c| c > 0),
            _ => None,
        };
        self.step_inner(seat, action.clone())?;
        self.sequence += 1;
        self.last_transition = Some(Transition {
            sequence: self.sequence,
            player: seat,
            action,
            success,
        });
        Ok(())
    }
    fn step_inner(&mut self, seat: usize, action: Action) -> Result<(), String> {
        // Hot path: validate directly without allocating the legal-action vector.
        let legal = seat < self.players.len()
            && match &action {
                Action::NextRound => self.phase == Phase::RoundEnd,
                Action::Cast { spell } => {
                    seat == self.turn
                        && self.phase == Phase::Playing
                        && (self.minimum..=8).contains(spell)
                }
                Action::Stop => {
                    seat == self.turn && self.phase == Phase::Playing && self.cast_count > 0
                }
                Action::TakeSecret { index } => {
                    seat == self.turn
                        && self.phase == Phase::ChooseSecret
                        && self.secret_pool.get(*index).is_some_and(Option::is_some)
                }
            };
        if !legal {
            return Err("当前不能执行该行动".into());
        }
        match action {
            Action::NextRound => self.deal(),
            Action::Stop => {
                self.log("stop", None, None);
                self.end_turn();
            }
            Action::TakeSecret { index } => {
                self.players[seat]
                    .secrets
                    .push(self.secret_pool[index].take().unwrap());
                self.log("take_secret", Some(4), None);
                self.phase = Phase::Playing;
                self.check_round();
            }
            Action::Cast { spell } => {
                let before = if self.record_events {
                    self.players.iter().map(|p| p.hp as i8).collect()
                } else {
                    vec![]
                };
                if self.players[seat].hand[spell as usize] == 0 {
                    let damage = if spell == 1 {
                        self.random(3) as u8 + 1
                    } else {
                        1
                    };
                    self.players[seat].hp = self.players[seat].hp.saturating_sub(damage);
                    self.log_cast(
                        "miscast",
                        spell,
                        if spell == 1 { Some(damage) } else { None },
                        before,
                    );
                    if self.players[seat].hp == 0 {
                        self.finish("backfire", None);
                    } else {
                        self.end_turn();
                    }
                    return Ok(());
                }
                self.players[seat].hand[spell as usize] -= 1;
                self.board[spell as usize] += 1;
                self.minimum = spell;
                self.cast_count += 1;
                let n = self.players.len();
                let left = (seat + 1) % n;
                let right = (seat + n - 1) % n;
                let die = if spell == 1 || spell == 3 {
                    Some(self.random(3) as u8 + 1)
                } else {
                    None
                };
                match spell {
                    1 | 2 => {
                        let damage = die.unwrap_or(1);
                        for i in 0..n {
                            if i != seat {
                                self.damage(i, damage);
                            }
                        }
                        if spell == 2 {
                            self.heal(seat, 1);
                        }
                    }
                    3 => self.heal(seat, die.unwrap()),
                    4 => {
                        if self.secret_pool.iter().any(Option::is_some) {
                            self.phase = Phase::ChooseSecret;
                        }
                    }
                    5 => {
                        self.damage(left, 1);
                        if left != right {
                            self.damage(right, 1);
                        }
                    }
                    6 => self.damage(left, 1),
                    7 => self.damage(right, 1),
                    8 => self.heal(seat, 1),
                    _ => unreachable!(),
                }
                self.log_cast("cast", spell, die, before);
                if self.phase != Phase::ChooseSecret {
                    self.check_round();
                }
            }
        }
        Ok(())
    }
    fn damage(&mut self, seat: usize, n: u8) {
        self.players[seat].hp = self.players[seat].hp.saturating_sub(n);
    }
    fn heal(&mut self, seat: usize, n: u8) {
        self.players[seat].hp = (self.players[seat].hp + n).min(6);
    }
    fn end_turn(&mut self) {
        while self.hand_count(self.turn) < 5 {
            if let Some(s) = self.deck.pop() {
                self.players[self.turn].hand[s as usize] += 1;
            } else {
                break;
            }
        }
        self.turn = (self.turn + 1) % self.players.len();
        self.minimum = 1;
        self.cast_count = 0;
    }
    fn check_round(&mut self) {
        // Resolve the spell completely, then empty hand takes precedence (both award caster 3).
        if self.hand_count(self.turn) == 0 {
            self.finish("empty_hand", Some(self.turn));
        } else if self.players.iter().any(|p| p.hp == 0) {
            self.finish("knockout", Some(self.turn));
        }
    }
    fn finish(&mut self, reason: &str, winner: Option<usize>) {
        if reason == "empty_hand" {
            for (i, p) in self.players.iter_mut().enumerate() {
                if Some(i) != winner {
                    p.hp = 0;
                }
            }
        }
        let gains: Vec<u32> = self
            .players
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (if Some(i) == winner {
                    3
                } else if p.hp > 0 {
                    1
                } else {
                    0
                }) + if p.hp > 0 { p.secrets.len() as u32 } else { 0 }
            })
            .collect();
        for (p, gain) in self.players.iter_mut().zip(&gains) {
            p.score += gain;
        }
        self.result = Some(RoundResult {
            reason: reason.into(),
            winner,
            gains: gains.clone(),
        });
        let candidates: Vec<usize> = (0..self.players.len())
            .filter(|&i| self.players[i].score >= 8)
            .collect();
        self.phase = if candidates.is_empty() {
            Phase::RoundEnd
        } else {
            let best = candidates
                .iter()
                .map(|&i| (gains[i], self.players[i].hp))
                .max()
                .unwrap();
            self.winners = candidates
                .into_iter()
                .filter(|&i| (gains[i], self.players[i].hp) == best)
                .collect();
            Phase::Finished
        };
        self.log("round_end", None, None);
        self.turn = (self.turn + 1) % self.players.len();
        self.minimum = 1;
        self.cast_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(n: usize) -> Game {
        let mut g = Game::new(n, 42, 0).unwrap();
        g.events.clear();
        g.players[0].hand = [0; 9];
        g.players[0].hand[8] = 2;
        g
    }
    #[test]
    fn public_effects_use_actual_damage_and_healing_before_settlement() {
        let mut g = fixture(4);
        g.players[0].hand[2] = 1;
        g.players[0].hp = 5;
        g.step(0, Action::Cast { spell: 2 }).unwrap();
        assert_eq!(g.events[0].hp_changes, [1, -1, -1, -1]);
        g.step(0, Action::Cast { spell: 8 }).unwrap();
        assert_eq!(g.events[1].hp_changes, [0; 4]);
        g.step(0, Action::Cast { spell: 8 }).unwrap();
        assert_eq!(g.events[2].hp_changes, [0; 4]);
        assert_eq!(g.players[1].hp, 0);
        let mut g = fixture(3);
        g.players[0].hp = 1;
        g.step(0, Action::Cast { spell: 1 }).unwrap();
        assert_eq!(g.events[0].hp_changes, [-1, 0, 0]);
    }

    #[test]
    fn conservation_and_setup() {
        for n in 2..=5 {
            for seed in 0..100 {
                let g = Game::new(n, seed, 0).unwrap();
                for s in 1..=8 {
                    let total: u8 = g.players.iter().map(|p| p.hand[s]).sum::<u8>()
                        + g.board[s]
                        + g.deck.iter().filter(|&&x| x == s as u8).count() as u8
                        + g.secret_pool
                            .iter()
                            .filter(|x| **x == Some(s as u8))
                            .count() as u8;
                    assert_eq!(total, s as u8);
                }
                assert_eq!(
                    g.board.iter().sum::<u8>(),
                    match n {
                        2 => 12,
                        3 => 6,
                        _ => 0,
                    }
                );
            }
        }
    }
    #[test]
    fn no_private_data_leak() {
        let g = Game::new(5, 99, 0).unwrap();
        let v = g.observe(Some(0));
        assert!(v.players[0].hand.is_none());
        assert!(v.players[1].hand.is_some());
        assert!(v.players[1].secrets.is_none());
        assert!(
            g.observe(None)
                .players
                .iter()
                .all(|p| p.hand.is_none() && p.secrets.is_none())
        );
        let json = serde_json::to_string(&v).unwrap();
        assert!(!json.contains("rng"));
        assert!(!json.contains("secret_pool"));
    }
    #[test]
    fn finished_and_all_hands_views() {
        let mut g = fixture(3);
        g.phase = Phase::RoundEnd;
        assert!(g.observe(Some(0)).players[0].hand.is_none());
        assert!(g.observe_with_own_hand(0).players[0].hand.is_some());
        g.phase = Phase::Finished;
        let default = g.observe(Some(0));
        assert!(default.players[0].hand.is_none());
        assert!(default.players[1].hand.is_some());
        assert!(g.observe(Some(1)).players[1].hand.is_none());
        let own = g.observe_with_own_hand(0);
        assert!(own.players[0].hand.is_some());
        assert!(own.players[1].secrets.is_none());
        assert!(g.observe(None).players.iter().all(|p| p.hand.is_none()));
        let all = g.observe_all_hands();
        assert!(all.players.iter().all(|p| p.hand.is_some()));
        assert!(all.players.iter().all(|p| p.secrets.is_none()));
        assert!(all.legal_actions.is_empty());
    }
    #[test]
    fn mandatory_cast_and_monotonic_chain() {
        let mut g = fixture(3);
        assert!(g.step(0, Action::Stop).is_err());
        g.step(0, Action::Cast { spell: 8 }).unwrap();
        let before = g.clone();
        assert!(g.step(0, Action::Cast { spell: 7 }).is_err());
        assert_eq!(
            serde_json::to_string(&g).unwrap(),
            serde_json::to_string(&before).unwrap()
        );
        assert!(g.step(1, Action::Cast { spell: 8 }).is_err());
        g.step(0, Action::Stop).unwrap();
        assert_eq!(g.turn, 1);
        assert_eq!(g.hand_count(0), 5);
    }
    #[test]
    fn two_player_lightning_hits_once() {
        let mut g = fixture(2);
        g.players[0].hand[5] = 1;
        g.step(0, Action::Cast { spell: 5 }).unwrap();
        assert_eq!(g.players[1].hp, 5);
    }
    #[test]
    fn dragon_backfire_d3_and_suicide_scoring() {
        for seed in 0..40 {
            let mut g = fixture(3);
            g.rng = seed;
            g.players[0].hp = 1;
            g.players[1].secrets = vec![2];
            g.step(0, Action::Cast { spell: 1 }).unwrap();
            assert_eq!(g.result.as_ref().unwrap().gains, vec![0, 2, 1]);
            assert!((1..=3).contains(&g.events[0].die.unwrap()));
        }
    }
    #[test]
    fn empty_hand_cancels_other_secret_awards() {
        let mut g = fixture(3);
        g.players[0].hand[8] = 1;
        g.players[0].secrets = vec![1];
        g.players[1].secrets = vec![2, 3];
        g.step(0, Action::Cast { spell: 8 }).unwrap();
        assert_eq!(g.result.as_ref().unwrap().gains, vec![4, 0, 0]);
        assert_eq!(g.players[1].hp, 0);
    }
    #[test]
    fn owl_on_last_stone_resolves_before_scoring() {
        let mut g = fixture(3);
        g.players[0].hand = [0; 9];
        g.players[0].hand[4] = 1;
        g.step(0, Action::Cast { spell: 4 }).unwrap();
        assert_eq!(g.phase, Phase::ChooseSecret);
        g.step(0, Action::TakeSecret { index: 2 }).unwrap();
        assert_eq!(g.result.unwrap().gains, vec![4, 0, 0]);
    }
    #[test]
    fn depleted_owl_and_deck() {
        let mut g = fixture(3);
        g.secret_pool = [None; 4];
        g.deck.clear();
        g.players[0].hand[4] = 1;
        g.step(0, Action::Cast { spell: 4 }).unwrap();
        assert_eq!(g.phase, Phase::Playing);
        g.step(0, Action::Stop).unwrap();
        assert_eq!(g.hand_count(0), 2);
    }
    #[test]
    fn area_damage_and_heal_are_atomic() {
        let mut g = fixture(4);
        g.players[0].hand[2] = 1;
        g.players[0].hp = 5;
        g.players[1].hp = 1;
        g.players[2].hp = 1;
        g.step(0, Action::Cast { spell: 2 }).unwrap();
        assert_eq!(
            g.players.iter().map(|p| p.hp).collect::<Vec<_>>(),
            vec![6, 0, 0, 5]
        );
        assert_eq!(g.result.unwrap().gains, vec![3, 0, 0, 1]);
    }
    #[test]
    fn tiebreak_uses_round_gain_then_hp() {
        let mut g = fixture(3);
        g.players[0].score = 5;
        g.players[1].score = 7;
        g.players[0].hand[6] = 1;
        g.players[1].hp = 1;
        g.players[2].score = 7;
        g.step(0, Action::Cast { spell: 6 }).unwrap();
        assert_eq!(g.winners, vec![0]);
        assert_eq!(g.phase, Phase::Finished);
    }
    #[test]
    fn resume_is_deterministic() {
        let mut a = Game::new(4, 7, 0).unwrap();
        let mut b: Game = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        for _ in 0..500 {
            if a.phase == Phase::Finished {
                break;
            }
            let actor = a.turn;
            let action = a.legal_actions(actor)[0].clone();
            a.step(actor, action.clone()).unwrap();
            b.step(actor, action).unwrap();
            assert_eq!(
                serde_json::to_string(&a).unwrap(),
                serde_json::to_string(&b).unwrap()
            );
        }
    }
    #[test]
    fn stress_preserves_all_stones_and_terminates() {
        for n in 2..=5 {
            for seed in 0..100 {
                let mut g = Game::new(n, seed, 0).unwrap();
                g.record_events = false;
                let mut count = 0;
                while g.phase != Phase::Finished {
                    count += 1;
                    assert!(count < 20000);
                    let actions = g.legal_actions(g.turn);
                    let action = actions[(seed as usize + count) % actions.len()].clone();
                    g.step(g.turn, action).unwrap();
                    assert!(g.players.iter().all(|p| p.hp <= 6));
                    for s in 1..=8 {
                        let total: usize = g
                            .players
                            .iter()
                            .map(|p| {
                                p.hand[s] as usize
                                    + p.secrets.iter().filter(|&&x| x == s as u8).count()
                            })
                            .sum::<usize>()
                            + g.board[s] as usize
                            + g.deck.iter().filter(|&&x| x == s as u8).count()
                            + g.secret_pool
                                .iter()
                                .filter(|x| **x == Some(s as u8))
                                .count();
                        assert_eq!(total, s);
                    }
                }
            }
        }
    }
}

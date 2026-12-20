//! Compact public record for each seat. No event log, secret faces or card identities
//! from draws are needed. An interrupted stream starts a fresh record.
use magician_engine::{Action, Observation};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Evidence {
    Played(u8),
    Absent(u8),
    Draw,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Seat {
    pub initial: u8,
    pub evidence: Vec<Evidence>,
    pub first: [u8; 9],
    pub recent_first: [u8; 9],
    pub failed: [u8; 9],
    pub played: [u8; 9],
    pub combo: [u8; 9],
    /// Number of draws since last failure (or 255 if unknown).
    pub absent: [u8; 9],
    pub used: [u8; 9],
    pub signals: [u8; 9],
    pub recent: [u8; 9],
    pub turns: u8,
    pub draws: u8,
    pub hand: u8,
}

impl Default for Seat {
    fn default() -> Self {
        Self {
            initial: 5,
            evidence: vec![],
            first: [0; 9],
            recent_first: [0; 9],
            failed: [0; 9],
            played: [0; 9],
            combo: [0; 9],
            absent: [255; 9],
            used: [255; 9],
            signals: [0; 9],
            recent: [0; 9],
            turns: 0,
            draws: 0,
            hand: 5,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct History {
    pub seats: [Seat; 5],
    #[serde(default)]
    pub(super) choices: super::opportunities::Record,
    round: u32,
    sequence: u64,
}

impl History {
    pub fn update(&mut self, o: &Observation) {
        if self.round == o.round && self.sequence == o.sequence {
            return;
        }
        let fresh = self.round != o.round || self.sequence.checked_add(1) != Some(o.sequence);
        self.choices.update(o, fresh);
        if fresh {
            self.seats = Default::default();
            for (seat, p) in self.seats.iter_mut().zip(&o.players) {
                seat.hand = p.hand_count;
                seat.initial = p.hand_count;
            }
        } else if let Some(t) = o
            .last_transition
            .as_ref()
            .filter(|t| t.sequence == o.sequence && t.player < o.players.len())
        {
            let i = t.player;
            if let Action::Cast { spell: s @ 1..=8 } = t.action {
                let s = s as usize;
                let first = self.seats[i].combo.iter().all(|&v| v == 0);
                for (j, other) in self.seats.iter_mut().enumerate().take(o.players.len()) {
                    if i != j {
                        if first {
                            other.first[s] = other.first[s].saturating_add(1);
                            other.recent_first[s] = other.recent_first[s].saturating_add(1);
                        }
                        if t.success == Some(false) {
                            other.failed[s] = other.failed[s].saturating_add(1);
                        }
                        other.signals[s] = other.signals[s].saturating_add(1);
                        other.recent[s] = other.recent[s].saturating_add(1);
                    }
                }
                let seat = &mut self.seats[i];
                if t.success == Some(true) {
                    seat.evidence.push(Evidence::Played(s as u8));
                    seat.played[s] = seat.played[s].saturating_add(1);
                    seat.combo[s] = seat.combo[s].saturating_add(1);
                    seat.used[s] = 0;
                } else if t.success == Some(false) {
                    seat.evidence.push(Evidence::Absent(s as u8));
                    seat.absent[s] = 0;
                }
            }
            let seat = &mut self.seats[i];
            if matches!(t.action, Action::Stop) || t.success == Some(false) {
                let drawn = o.players[i].hand_count.saturating_sub(seat.hand);
                seat.evidence
                    .extend(std::iter::repeat_n(Evidence::Draw, drawn as usize));
                for s in 1..=8 {
                    seat.absent[s] = seat.absent[s].saturating_add(drawn);
                    seat.used[s] = seat.used[s].saturating_add(drawn);
                }
                seat.draws = seat.draws.saturating_add(drawn);
                seat.turns = seat.turns.saturating_add(1);
                seat.recent = [0; 9];
                seat.recent_first = [0; 9];
                seat.combo = [0; 9];
            }
            seat.hand = o.players[i].hand_count;
        }
        self.sequence = o.sequence;
        self.round = o.round;
    }
}

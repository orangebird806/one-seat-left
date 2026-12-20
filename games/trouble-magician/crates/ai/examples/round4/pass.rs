//! At a voluntary handoff, consider concealing a unique immediate threat.
//! A non-dragon miscast costs one HP and has the same refill as stopping.
use magician_ai::insight::equity::{Position, Table};
use magician_engine::{Action, Observation, Phase};

pub(super) fn wins(p: Position, spell: usize, table: &Table) -> bool {
    let after = p.hit(1, spell, 3);
    let clear = after.hand[1] == 0;
    (clear || after.hp[..4].contains(&0))
        && after.score[1] + after.secret[1] + 3 >= 8
        && after.finish(table, 1, true, clear)[1] > 0.5
}

/// A feasible and unambiguous spell number. When another spell could
/// also immediately win, discouraging just one of them is less valuable.
pub fn target(o: &Observation, unseen: &[u8; 9], table: &Table) -> Option<usize> {
    if o.players.len() != 4
        || o.phase != Phase::Playing
        || o.viewer != Some(o.turn)
        || o.players[o.turn].hp < 2
        || !o.legal_actions.contains(&Action::Stop)
    {
        return None;
    }
    let hand = o.players[(o.turn + 1) % 4].hand.as_deref()?;
    let p = Position::new(o);
    let mut target = None;
    for &s in hand {
        let s = usize::from(s);
        if wins(p, s, table) {
            if s == 1 || s < o.minimum as usize || unseen[s] != 0 || target.is_some_and(|a| a != s)
            {
                return None;
            }
            target = Some(s);
        }
    }
    target.filter(|&s| o.legal_actions.contains(&Action::Cast { spell: s as u8 }))
}

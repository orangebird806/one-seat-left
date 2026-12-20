//! A control for a full match, not just conditional value at a hand-picked
//! decision. Fork once, on the first deliberate dragon miss by entrant zero.
//! Without such a call the two matches are identical by construction.
use crate::entrant::Bot;
use magician_ai::{Version, policy::action_id};
use magician_engine::{Action, Game, Phase};
use serde::Serialize;

#[derive(Serialize)]
pub struct Pair {
    pub seed: u64,
    pub offset: usize,
    pub sequence: u64,
    pub ordinary: usize,
    pub enabled: Vec<usize>,
    pub disabled: Vec<usize>,
}

fn ordinary(g: &Game, actor: &mut Bot<'_>) -> Action {
    // For a deliberate dragon miss the two entries are the proposed
    // feint and the planner's actual choice before the override (including
    // any information penalty). Do not maximize raw values a second time.
    let view = g.observe(Some(g.turn));
    assert_eq!(actor.agent.version, Version::Expert4);
    let d = actor.agent.decide(&view).unwrap();
    assert_eq!(d.action, Action::Cast { spell: 1 });
    assert_eq!(d.probabilities[1], 0.);
    assert_eq!(d.estimates.len(), 2);
    let normal = d
        .estimates
        .into_iter()
        .find(|e| e.action != d.action)
        .unwrap();
    assert!(matches!(normal.action, Action::Cast { spell: 2..=8 }));
    normal.action
}

impl Pair {
    pub fn start(seed: u64, offset: usize, g: &Game, actors: &[Bot<'_>]) -> Self {
        let mut game = g.clone();
        let mut bots = actors.to_vec();
        let seat = g.turn;
        assert_eq!((seat + offset) % 4, 0);
        let first = ordinary(&game, &mut bots[seat]);
        let id = action_id(&first);
        game.step(seat, first).unwrap();
        while game.phase != Phase::Finished {
            for (i, bot) in bots.iter_mut().enumerate() {
                bot.observe(&game.observe(Some(i)));
            }
            let i = game.turn;
            let o = game.observe(Some(i));
            let mut action = bots[i].act(&o);
            if i == seat
                && action == (Action::Cast { spell: 1 })
                && o.players
                    .iter()
                    .any(|p| p.hand.as_ref().is_some_and(|h| h.contains(&1)))
            {
                action = ordinary(&game, &mut bots[i]);
            }
            game.step(i, action).unwrap();
            assert!(game.sequence < 20000);
        }
        Pair {
            seed,
            offset,
            sequence: g.sequence,
            ordinary: id,
            enabled: Vec::new(),
            disabled: game.winners.into_iter().map(|s| (s + offset) % 4).collect(),
        }
    }
}

//! Paired continuations from a recorded public history, for offline measurement only.
use crate::{
    entrant::{Bot, Entry},
    round4::{self, Record},
};
use magician_ai::{features, policy::action_id};
use magician_engine::{Action, Game, Phase};
use serde_json::{Value, json};

pub fn initial(seed: u64, seat: usize) -> u64 {
    seed.wrapping_mul(17_994_403) ^ (33_881 * (seat as u64 + 1))
}

pub fn restore<'a>(r: &Record, sequence: u64, seat: usize, entry: &'a Entry) -> (Game, Bot<'a>) {
    let mut game = round4::start(4, r.seed);
    let mut bot = entry.spawn(initial(r.seed, seat));
    bot.observe(&game.observe(Some(seat)));
    for &id in &r.actions[..sequence as usize] {
        game.step(game.turn, features::action(id as usize).unwrap())
            .unwrap();
        bot.observe(&game.observe(Some(seat)));
    }
    (game, bot)
}

/// Only the scorekeeper has access to the true deal. On subsequent moves
/// every agent sees its own projection, including across round boundaries.
pub fn play(g: &Game, players: &[Bot<'_>], first: Action, neutral: bool, watched: usize) -> Value {
    let mut game = g.clone();
    let mut bots = players.to_vec();
    let a = g.turn;
    let b = (a + 1) % 4;
    let mut actions = vec![action_id(&first)];
    game.step(a, first).unwrap();
    let damage = g.players[a].hp.saturating_sub(game.players[a].hp);
    let mut guess = None;
    let mut reply = None;
    let mut immediate = false;
    let mut end = None;
    loop {
        if end.is_none()
            && let Some(result) = &game.result
        {
            immediate = game.phase == Phase::Finished;
            end = Some(json!({"gains":result.gains,"steps":actions.len(),
                "hp":game.players.iter().map(|p|p.hp).collect::<Vec<_>>()}));
        }
        if game.phase == Phase::Finished {
            break;
        }
        for (i, bot) in bots.iter_mut().enumerate() {
            bot.observe_control(
                &game.observe(Some(i)),
                neutral && actions.len() == 1 && i == b,
            );
        }
        let actor = game.turn;
        let action = bots[actor].act(&game.observe(Some(actor)));
        if actor == b && reply.is_none() && end.is_none() {
            let obs = game.observe(Some(b));
            let adjusted = bots[b].decision_belief(&obs);
            let belief = adjusted
                .as_ref()
                .unwrap_or_else(|| bots[b].agent.belief.as_ref().unwrap());
            guess = Some(belief.probabilities()[watched]);
            reply = Some(action_id(&action));
        }
        actions.push(action_id(&action));
        game.step(actor, action).unwrap();
        assert!(actions.len() < 20000);
    }
    let share = |i| f64::from(game.winners.contains(&i)) / game.winners.len() as f64;
    json!({"caller":share(a),"target":share(b),"guess":guess,"reply":reply,
        "winner":game.winners,"damage":damage,"round":end,"terminal":immediate,"actions":actions})
}

use super::*;
use crate::{Agent, belief, rng::Rng};
use equity::Position;
use magician_engine::{Action, Game, Phase};
use value::Marginals;

#[test]
fn rare_owl_faces_cannot_hide_a_certain_finish() {
    struct Handoff;
    impl value::Evaluator for Handoff {
        fn share(
            &self,
            _: &[f32; value::INPUT],
            _: usize,
            _: &equity::Table,
            _: &awareness::Clues,
        ) -> f64 {
            0.05
        }
    }
    let mut g = (0..100)
        .map(|seed| Game::new(4, seed, 0).unwrap())
        .find(|g| g.players[0].hand[4] > 0 && g.players[0].hand[8] > 0)
        .unwrap();
    // The two remaining stones are known with certainty in this posterior.
    // Clearing with the owl's point is a win for every possible secret face.
    g.players[0].score = 4;
    let hand = std::array::from_fn(|i| u8::from(i == 4 || i == 8));
    for (i, &c) in hand.iter().enumerate() {
        g.board[i] += g.players[0].hand[i] - c;
    }
    g.players[0].hand = hand;
    let o = g.observe(Some(0));
    let mut b = Belief::new(&o).unwrap();
    b.hypotheses = vec![belief::Hypothesis { hand, weight: 1. }];
    let evaluate = |follow_reveal, depth| {
        let limits = turn::Limits {
            threshold: 0.99,
            follow_reveal,
            depth,
            ..Default::default()
        };
        turn::plan(
            &o,
            &b,
            &History::default(),
            equity_table(),
            &Handoff,
            limits,
        )
    };
    assert!((evaluate(false, 2).values[4] - 0.05).abs() < 1e-10);
    assert!((evaluate(true, 1).values[4] - 0.05).abs() < 1e-10);
    let result = evaluate(true, 2);
    assert_eq!(result.choice, 4);
    assert!((result.values[4] - 1.).abs() < 1e-10);
}

#[test]
fn conditional_first_reply_matches_all_engine_dice_and_spells() {
    let table = equity_table();
    let mut partial = [0; 2];
    let mut owl_clear = 0;
    for seed in 0..128 {
        let mut g = Game::new(4, seed, 1).unwrap();
        for (i, p) in g.players.iter_mut().enumerate() {
            p.score = ((seed as usize * 3 + 5 * i) % 8) as u32;
            p.hp = 1 + ((seed as usize + i * 7) % 6) as u8;
        }
        if seed % 3 == 0 {
            let hand = &mut g.players[1].hand;
            let s = hand.iter().position(|&v| v > 0).unwrap();
            for spell in 1..=8 {
                let keep = u8::from(spell == s);
                g.board[spell] += hand[spell] - keep;
                hand[spell] = keep;
            }
        }
        let o = g.observe(Some(0));
        let x = value::Context::new(&o, &History::default(), table).encode(
            Position::new(&o),
            [0; 9],
            Marginals::default(),
            table,
        );
        let branches = response::Outcomes::new(&x, table);
        let replies = reach::Replies::new(&x, table);
        let mut total = 0.;
        for j in 0..8 {
            let spell = j as u8 + 1;
            let hit = g.players[1].hand[j + 1] > 0;
            let dice = if spell == 1 || (hit && spell == 3) {
                3
            } else {
                1
            };
            let mut seen = [false; 3];
            let mut end = 0.;
            let mut gain = 0.;
            for rng in 0..100 {
                let mut game = g.clone();
                game.rng = rng;
                game.step(1, Action::Cast { spell }).unwrap();
                let die = game.events.iter().find_map(|event| event.die).unwrap_or(1) as usize;
                if std::mem::replace(&mut seen[die - 1], true) {
                    continue;
                }
                if game.phase == Phase::ChooseSecret {
                    game.step(1, game.legal_actions(1)[0].clone()).unwrap();
                    owl_clear += usize::from(game.result.is_some());
                }
                if game.result.is_some() {
                    end += 1. / dice as f32;
                    let value = if game.phase == Phase::Finished {
                        f32::from(game.winners.contains(&0)) / game.winners.len() as f32
                    } else {
                        let p = Position::new(&game.observe(Some(0)));
                        table.start(4, p.score, game.turn)[0]
                    };
                    gain += value / dice as f32;
                }
                if seen[..dice].iter().all(|x| *x) {
                    break;
                }
            }
            assert!(seen[..dice].iter().all(|x| *x));
            assert!((end - branches.end[j]).abs() < 1e-6);
            assert!((gain - branches.gain[j]).abs() < 1e-6);
            assert!((end - replies.end[j]).abs() < 1e-6);
            assert!((gain - replies.payoff[j]).abs() < 1e-6);
            if end > 0. && end < 1. {
                partial[usize::from(hit)] += 1;
            }
            total += (gain + (1. - end) * 0.36) / 8.;
        }
        assert!((branches.expected(&[0.; 8], 0.36) - total as f64).abs() < 1e-6);
    }
    assert!(partial.iter().all(|&x| x > 0) && owl_clear > 0);
}

#[test]
fn reachable_outcomes_cover_complete_engine_turns() {
    fn play(g: &Game, values: &mut [Vec<f32>; reach::EVENTS]) {
        if let Some(r) = &g.result {
            let p = Position::new(&g.observe(Some(0)));
            let k = match r.reason.as_str() {
                "empty_hand" => 1,
                "backfire" => 2,
                "knockout" => reach::knockout(p.hp),
                _ => unreachable!(),
            };
            let gain = if g.phase == Phase::Finished {
                f32::from(g.winners.contains(&0)) / g.winners.len() as f32
            } else {
                equity_table().start(4, p.score, g.turn)[0]
            };
            values[k].push(gain);
        } else if g.turn != 1 {
            values[0].push(0.);
        } else if g.phase == Phase::ChooseSecret {
            let mut q = g.clone();
            q.step(1, q.legal_actions(1)[0].clone()).unwrap();
            play(&q, values);
        } else {
            for action in g.legal_actions(1) {
                let mut dice = [false; 4];
                for rng in 0..100 {
                    let mut q = g.clone();
                    q.events.clear();
                    q.rng = rng;
                    q.step(1, action.clone()).unwrap();
                    let d = q.events.iter().find_map(|e| e.die).unwrap_or(0) as usize;
                    if !std::mem::replace(&mut dice[d], true) {
                        play(&q, values);
                    }
                    if d == 0 || dice[1..].iter().all(|v| *v) {
                        break;
                    }
                }
            }
        }
    }
    let table = equity_table();
    for seed in 0..48 {
        let mut g = Game::new(4, seed, 1).unwrap();
        for (i, p) in g.players.iter_mut().enumerate() {
            p.score = ((seed as usize * 3 + 5 * i) % 8) as u32;
            p.hp = 1 + ((seed as usize + i * 7) % 6) as u8;
        }
        if seed == 0 {
            g.players[1].hand = [0, 0, 0, 0, 0, 0, 0, 0, 5];
        }
        let o = g.observe(Some(0));
        let x = value::Context::new(&o, &History::default(), table).encode(
            Position::new(&o),
            [0; 9],
            Marginals::default(),
            table,
        );
        let range = reach::Range::new(&x, table);
        let split = reach::Replies::new(&x, table);
        assert_eq!(range.possible, split.full.possible);
        assert_eq!(range.low, split.full.low);
        assert_eq!(range.high, split.full.high);
        let mut bad = [0.; reach::OUTPUTS];
        for (j, reply) in split.later.iter().enumerate() {
            let mut values = std::array::from_fn(|_| Vec::new());
            let mut seen = [false; 4];
            for rng in 0..100 {
                let mut q = g.clone();
                q.rng = rng;
                q.events.clear();
                q.step(1, Action::Cast { spell: j as u8 + 1 }).unwrap();
                let die = q.events.iter().find_map(|e| e.die).unwrap_or(0) as usize;
                if !std::mem::replace(&mut seen[die], true) {
                    if q.phase == Phase::ChooseSecret {
                        q.step(1, q.legal_actions(1)[0].clone()).unwrap();
                    }
                    if q.result.is_none() {
                        play(&q, &mut values);
                    }
                }
                if die == 0 || seen[1..].iter().all(|v| *v) {
                    break;
                }
            }
            for (k, results) in values.iter().enumerate() {
                assert_eq!(
                    reply.possible[k],
                    !results.is_empty(),
                    "seed {seed}, first {}, event {k}",
                    j + 1
                );
                if results.is_empty() {
                    bad[13 + 10 * j + k] = 1e7;
                } else if k > 0 {
                    assert_eq!(results.iter().copied().fold(1., f32::min), reply.low[k]);
                    assert_eq!(results.iter().copied().fold(0., f32::max), reply.high[k]);
                }
            }
        }
        let filtered = split.expected(&bad, 0.1);
        assert!((0.0..=1.0).contains(&filtered));
        assert_eq!(filtered, split.expected(&[0.; reach::OUTPUTS], 0.1));
        let mut outcomes = std::array::from_fn(|_| Vec::new());
        play(&g, &mut outcomes);
        let mut logits = [0.; 24];
        for (k, results) in outcomes.iter().enumerate() {
            assert_eq!(range.possible[k], !results.is_empty());
            if results.is_empty() {
                logits[5 + k] = 1e7;
            } else if k > 0 {
                let lo = results.iter().copied().fold(1., f32::min);
                let hi = results.iter().copied().fold(0., f32::max);
                assert_eq!((lo, hi), (range.low[k], range.high[k]));
            }
        }
        assert_eq!(range.expected(&logits, 0.1), range.expected(&[0.; 24], 0.1));
    }
}

#[test]
fn predicted_hits_and_finish_match_engine_in_every_relative_seat() {
    let table = equity_table();
    let mut covered = [0u8; 9];
    let mut cases = [0; 3];
    for n in 2..=5 {
        for seed in 0..130 {
            let actor = seed as usize % n;
            let viewer = (seed as usize / n) % n;
            let rel = (actor + n - viewer) % n;
            let mut g = Game::new(n, seed, actor).unwrap();
            for (i, p) in g.players.iter_mut().enumerate() {
                p.score = ((seed as usize * 3 + 5 * i) % 8) as u32;
                p.hp = 1 + ((seed as usize + i * 7) % 6) as u8;
            }
            let s = g.players[actor].hand.iter().rposition(|&v| v > 0).unwrap();
            let s = if seed % 2 == 0 {
                g.players[actor].hand.iter().position(|&v| v > 0).unwrap()
            } else {
                s
            };
            if seed % 3 == 0 {
                let hand = &mut g.players[actor].hand;
                for spell in 1..=8 {
                    let keep = u8::from(spell == s);
                    g.board[spell] += hand[spell] - keep;
                    hand[spell] = keep;
                }
            }
            if seed % 4 == 1 {
                g.players[viewer]
                    .secrets
                    .push(g.secret_pool[0].take().unwrap());
            }
            let start = Position::new(&g.observe(Some(viewer)));
            g.step(actor, Action::Cast { spell: s as u8 }).unwrap();
            let die = g
                .events
                .iter()
                .find(|e| e.kind == "cast")
                .unwrap()
                .die
                .unwrap_or(1);
            covered[s] |= 1 << (die - 1);
            if g.phase == Phase::ChooseSecret {
                g.step(actor, g.legal_actions(actor)[0].clone()).unwrap();
            }
            let expected = Position::new(&g.observe(Some(viewer)));
            let hit = start.hit(rel, s, die);
            let empty = hit.hand[rel] == 0;
            assert_eq!(hit.hand, expected.hand);
            assert_eq!(hit.slots, expected.slots);
            assert_eq!(hit.secret, expected.secret);
            if !empty {
                assert_eq!(hit.hp, expected.hp);
            }
            assert_eq!(g.result.is_some(), empty || hit.hp[..n].contains(&0));
            if g.result.is_none() {
                cases[0] += 1;
                continue;
            }
            let actual = hit.finish(table, rel, true, empty);
            if g.phase == Phase::Finished {
                cases[1] += 1;
                for (i, &share) in actual[..n].iter().enumerate() {
                    let won = g.winners.contains(&((viewer + i) % n));
                    assert_eq!(share, f32::from(won) / g.winners.len() as f32);
                }
            } else {
                cases[2] += 1;
                assert_eq!(
                    actual,
                    table.start(n, expected.score, (g.turn + n - viewer) % n)
                );
            }
        }
    }
    assert_eq!(&covered[1..], &[7, 1, 7, 1, 1, 1, 1, 1]);
    assert!(cases.iter().all(|&x| x > 0));
}

#[test]
fn simultaneous_finish_uses_round_gain_then_hp_including_split_victories() {
    let table = equity_table();
    let mut p = Position {
        n: 4,
        score: [7, 5, 7, 6, 0],
        hp: [6, 3, 2, 4, 0],
        secret: [0, 2, 2, 1, 0],
        ..Default::default()
    };
    assert_eq!(p.finish(table, 0, true, false), [1., 0., 0., 0., 0.]);
    p.hp[0] = 3;
    assert_eq!(p.finish(table, 0, true, false), [0.5, 0.5, 0., 0., 0.]);
    p.hp[0] = 0;
    assert_eq!(p.finish(table, 0, false, false), [0., 1., 0., 0., 0.]);
    p.hp[0] = 1;
    assert_eq!(p.finish(table, 0, true, true), [1., 0., 0., 0., 0.]);
    p.secret[1] = 3;
    p.secret[2] = 0;
    p.score[1] = 4;
    p.hp[0] = 6;
    assert_eq!(p.finish(table, 0, true, false), [0., 1., 0., 0., 0.]);
}

#[test]
fn training_views_can_be_reconstructed_without_any_private_secret() {
    let mut rng = Rng(17184);
    let mut seen = 0;
    let mut secrets = 0;
    for n in 2..=5 {
        let mut g = Game::new(n, 269, 0).unwrap();
        let mut history = History::default();
        while g.phase != Phase::Finished {
            history.update(&g.observe(None));
            let actor = g.turn;
            let o = g.observe(Some(actor));
            if g.phase == Phase::Playing {
                let teacher = observer::View::new(&o, actor, &history).encode(&[0; 9]);
                for seat in 0..n {
                    if seat == actor {
                        continue;
                    }
                    let view = g.observe(Some(seat));
                    let observed = observer::View::new(&view, actor, &history);
                    // Only the test scorekeeper can supply the correct hypothesis.
                    let x = observed.encode(&g.players[seat].hand);
                    assert!(teacher.iter().zip(x).all(|(a, b)| (a - b).abs() < 1e-6));
                    {
                        let train =
                            observer::View::detailed(&o, actor, &history).encode_detailed(&[0; 9]);
                        let known = observer::View::detailed(&view, actor, &history)
                            .encode_detailed(&g.players[seat].hand);
                        assert!(train.iter().zip(known).all(|(a, b)| (a - b).abs() < 1e-6));
                        let train = observer::View::rich(&o, actor, &history).encode_rich(&[0; 9]);
                        let known = observer::View::rich(&view, actor, &history)
                            .encode_rich(&g.players[seat].hand);
                        assert!(train.iter().zip(known).all(|(a, b)| (a - b).abs() < 1e-6));
                        let informed = observer::View::informed(&view, actor, &history)
                            .encode_informed(&g.players[seat].hand);
                        assert_eq!(&informed[..observer::RICH], &known);
                        assert!(informed.iter().all(|v| (0.0..=1.).contains(v)));
                        let train = observer::View::sequential(&o, actor, &history)
                            .encode_sequential(&[0; 9]);
                        let online = observer::View::sequential(&view, actor, &history)
                            .encode_sequential(&g.players[seat].hand);
                        assert_eq!(&online[..observer::RICH], &known);
                        assert!(train.iter().zip(online).all(|(a, b)| (a - b).abs() < 1e-6));
                    }
                    secrets += usize::from(o.players[actor].secret_count > 0);
                    seen += 1;
                }
            }
            let acts = g.legal_actions(actor);
            let a = if o.minimum <= 4 && g.players[actor].hand[4] > 0 && g.phase == Phase::Playing {
                Action::Cast { spell: 4 }
            } else {
                acts[rng.index(acts.len())].clone()
            };
            g.step(actor, a).unwrap();
        }
    }
    assert!(seen > 150 && secrets > 0);
}

#[test]
fn handoff_marginals_equal_explicit_refill_enumeration() {
    for n in 2..=5 {
        for seed in 0..12 {
            let mut g = Game::new(n, seed, 0).unwrap();
            let mut b = Belief::new(&g.observe(Some(0))).unwrap();
            for _ in 0..(seed % 4 + 1) {
                let spell = (g.minimum..=8)
                    .find(|&s| g.players[0].hand[s as usize] > 0)
                    .unwrap();
                g.step(0, Action::Cast { spell }).unwrap();
                b.update_supported(&g.observe(Some(0))).unwrap();
                if g.phase == Phase::ChooseSecret {
                    g.step(0, g.legal_actions(0)[0].clone()).unwrap();
                    b.update_supported(&g.observe(Some(0))).unwrap();
                }
            }
            let mut projected = Position::new(&g.observe(Some(0)));
            let mut m = Marginals::new(&b);
            turn::refill(&mut projected, b.unseen, &mut m);
            g.step(0, Action::Stop).unwrap();
            b.update_supported(&g.observe(Some(0))).unwrap();
            assert_eq!(projected.hand[0], b.hand_count);
            assert_eq!(projected.deck as usize, g.deck.len());
            let expected = Marginals::new(&b);
            for i in 1..=8 {
                assert!((m.prob[i] - expected.prob[i]).abs() < 3e-6);
                assert!((m.mean[i] - expected.mean[i]).abs() < 3e-6);
            }
        }
    }
}

#[test]
fn expert_uses_only_its_view_resumes_and_never_drops_physical_hands() {
    let mut g = Game::new(4, 7132, 1).unwrap();
    g.players[1].secrets.push(g.secret_pool[2].take().unwrap());
    let mut hidden = g.clone();
    std::mem::swap(&mut hidden.players[1].secrets[0], &mut hidden.deck[0]);
    let mut bot = Agent::for_players("expert", 4, 719);
    let mut other = bot.clone();
    let mut exact = Belief::new(&g.observe(Some(0))).unwrap();
    let mut seen = 0;
    let mut rng = Rng(98148);
    for _ in 0..50 {
        let mut o = g.observe(Some(0));
        let obscured = hidden.observe(Some(0));
        o.events.clear();
        bot.observe(&o).unwrap();
        exact.update_supported(&o).unwrap();
        other.observe(&obscured).unwrap();
        bot.observe(&o).unwrap();
        let b = bot.belief.as_ref().unwrap();
        assert_eq!(b.resets, 0);
        assert!(b.hypotheses.iter().all(|h| h.weight > 0.));
        assert_eq!(
            b.hypotheses
                .iter()
                .map(|h| h.hand)
                .collect::<Vec<belief::Hand>>(),
            exact.hypotheses.iter().map(|h| h.hand).collect::<Vec<_>>()
        );
        if g.turn == 0 && g.phase == Phase::Playing {
            let data = serde_json::to_vec(&bot).unwrap();
            assert_eq!(data, serde_json::to_vec(&other).unwrap());
            let adjusted = adjusted(&o, b, bot.insight.as_deref().unwrap()).unwrap();
            assert!(adjusted.hypotheses.iter().all(|h| h.weight > 0.));
            assert!((adjusted.hypotheses.iter().map(|h| h.weight).sum::<f64>() - 1.).abs() < 1e-9);
            other = serde_json::from_slice(&data).unwrap();
            let a = bot.decide(&o).unwrap();
            let alt = other.decide(&obscured).unwrap();
            assert_eq!(data, serde_json::to_vec(&bot).unwrap());
            assert_eq!(a.probabilities, adjusted.probabilities());
            assert_eq!(a.action, alt.action);
            assert_eq!(a.probabilities, alt.probabilities);
            assert!(!a.estimates.is_empty());
            assert!(
                a.estimates
                    .iter()
                    .all(|e| (0.0..=1.000001).contains(&e.value))
            );
            seen += 1;
        }
        if g.phase == Phase::RoundEnd || g.deck.len() <= 5 {
            break;
        }
        let actions = g.legal_actions(g.turn);
        let a = actions[rng.index(actions.len())].clone();
        g.step(g.turn, a.clone()).unwrap();
        hidden.step(hidden.turn, a).unwrap();
    }
    assert!(seen > 0 && bot.insight.as_ref().unwrap().updates > 0);
}

#[test]
fn timeline_preserves_the_raw_posterior_and_expires_at_round_boundaries() {
    let mut g = Game::new(4, 8291, 0).unwrap();
    let o = g.observe(Some(2));
    let model = opponent_model(4);
    let mut a = Belief::new(&o).unwrap();
    let mut b = a.clone();
    let mut left = observer::Memory::default();
    left.init(&o);
    let mut right = left.clone();
    let opt = observer::Options {
        timeline: true,
        ..Default::default()
    };
    while g.phase != Phase::RoundEnd {
        let action = if g.phase == Phase::ChooseSecret {
            g.legal_actions(g.turn)[0].clone()
        } else {
            Action::Cast { spell: 8 }
        };
        g.step(g.turn, action).unwrap();
        let o = g.observe(Some(2));
        left.observe(&mut a, &o, model, opt).unwrap();
        right
            .observe(&mut b, &o, model, Default::default())
            .unwrap();
        let memory = serde_json::to_vec(&left).unwrap();
        left = serde_json::from_slice(&memory).unwrap();
        left.observe(&mut a, &o, model, opt).unwrap();
        assert_eq!(serde_json::to_vec(&left).unwrap(), memory);
        assert_eq!(a.probabilities(), b.probabilities());
    }
    assert_ne!(calibration::recent(&left), [0; calibration::EXTRA]);
    assert_eq!(calibration::recent(&right), [0; calibration::EXTRA]);
    g.step(g.turn, Action::NextRound).unwrap();
    left.observe(&mut a, &g.observe(Some(2)), model, opt)
        .unwrap();
    assert_eq!(calibration::recent(&left), [0; calibration::EXTRA]);
}

#[test]
fn a_miss_is_not_proof_a_listener_has_no_dragon() {
    let mut g = (0..1000)
        .map(|seed| Game::new(4, seed, 0).unwrap())
        .find(|g| g.players[1].hand[1] == 1)
        .unwrap();
    g.players[1].score = 5;
    g.players[3].hp = 2;
    let before = g.observe(Some(1));
    g.step(0, Action::Cast { spell: 1 }).unwrap();
    let after = g.observe(Some(1));
    let p = |bluff| {
        let mut m = observer::Memory::default();
        m.init(&before);
        let mut b = Belief::new(&before).unwrap();
        let opts = observer::Options {
            bluff,
            ..Default::default()
        };
        m.observe(&mut b, &after, opponent_model(4), opts).unwrap();
        let p = b.probabilities()[1];
        assert!(m.critical_miss);
        let decision = adjusted(&after, &b, &m).unwrap();
        assert!((decision.probabilities()[1] - p).abs() < 1e-12);
        m.observe(&mut b, &after, opponent_model(4), opts).unwrap();
        assert!(m.critical_miss);
        let mut ended = g.clone();
        ended.step(1, Action::Cast { spell: 1 }).unwrap();
        m.observe(&mut b, &ended.observe(Some(1)), opponent_model(4), opts)
            .unwrap();
        assert!(!m.critical_miss);
        p
    };
    let trust = p(0.);
    let guarded = p(0.12);
    assert!(0. < trust && trust < guarded && guarded < 1.);
}

#[test]
fn one_hp_round_concession_must_not_end_the_match() {
    let mut g = (0..1000)
        .map(|seed| Game::new(4, seed, 0).unwrap())
        .find(|g| g.players[1].hand[1] == 1)
        .unwrap();
    let eval = |g: &Game| {
        let o = g.observe(Some(0));
        turn::backfire(&o, &Belief::new(&o).unwrap(), equity_table())
    };
    assert!(eval(&g).is_none());
    g.players[0].hp = 1;
    let (s, value) = eval(&g).unwrap();
    assert_eq!(g.players[0].hand[s], 0);
    let mut end = g.clone();
    end.step(0, Action::Cast { spell: s as u8 }).unwrap();
    assert_eq!(end.phase, Phase::RoundEnd);
    let next = Position::new(&end.observe(Some(0)));
    assert_eq!(
        value,
        f64::from(equity_table().start(4, next.score, end.turn)[0])
    );
    g.players[1].score = 7;
    assert!(eval(&g).is_none());
}

#[test]
fn bad_networks_and_bad_tables_are_rejected() {
    let source = include_bytes!("../../../../models/round4/value-v1.bin");
    for bytes in [&source[..5], &source[..source.len() - 1]] {
        assert!(value::Value::load(bytes).is_err());
    }
    let mut invalid = source.to_vec();
    invalid[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(value::Value::load(&invalid).is_err());
    assert!(observer::Observer::load(source).is_err());
    assert!(equity::Table::load(&[]).is_err());
}

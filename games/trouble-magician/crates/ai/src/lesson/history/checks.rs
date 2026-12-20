use super::*;
use crate::{Agent, insight, lesson::Notebook};
use magician_engine::{Game, Phase};
use serde_json::Value;

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-8, "{a} vs {b}");
}

// A slow, independent reconstruction: run a fresh expert through the
// prefix only. Apply every remaining board update with the basic filter.
// Check all legal hands, not just the three visible on the page.
fn replay_cuts(history: &[Observation]) -> usize {
    let n = history[0].players.len();
    let mut teacher = Agent::for_players("expert", n, 0);
    let mut book = Notebook::default();
    for o in history {
        teacher.observe_lesson(o, &mut book).unwrap();
    }
    let actual = teacher.belief.as_ref().unwrap();
    assert!(book.history.cuts.len() <= MAX_STEPS);
    assert!(actual.hypotheses.len() * book.history.cuts.len() <= MAX_WEIGHTS);
    for cut in &book.history.cuts {
        let mut ordinary = Agent::for_players("expert", n, 13);
        let i = history
            .iter()
            .position(|o| o.sequence == cut.event.sequence)
            .unwrap();
        for o in &history[..i] {
            ordinary.observe(o).unwrap();
        }
        let mut dist = ordinary.belief.unwrap();
        for o in &history[i..] {
            dist.update_supported(o).unwrap();
        }
        assert!(aligned(&dist, actual));
        assert_eq!(cut.weights.len(), dist.hypotheses.len());
        for (&p, h) in cut.weights.iter().zip(dist.hypotheses) {
            near(p, h.weight);
        }
    }
    book.history.cuts.len()
}

#[test]
fn different_table_sizes_and_own_refills() {
    for n in 2..=5 {
        let mut g = Game::new(n, 976 + n as u64, n - 1).unwrap();
        let mut positions = vec![];
        for i in 0..30 {
            if matches!(g.phase, Phase::RoundEnd | Phase::Finished) {
                break;
            }
            positions.push(g.observe(Some(0)));
            let moves = g.legal_actions(g.turn);
            let action = moves
                .iter()
                .find(|m| matches!(m, Action::Stop))
                .unwrap_or(&moves[(i * 3 + 5) % moves.len()]);
            g.step(g.turn, action.clone()).unwrap();
        }
        assert!(replay_cuts(&positions) > 0);
    }
}

// For the leave-one-out test retain the *same* later evidence. Recover its
// likelihood ratio from two normalized distributions after conditioning,
// instead of inspecting the observer's intermediate, unnormalized weights.
fn leave_one_out(positions: &[Observation], skip: u64) -> Belief {
    let mut a = Agent::for_players("expert", 4, 17);
    a.observe(&positions[0]).unwrap();
    let mut control = a.belief.clone().unwrap();
    for o in &positions[1..] {
        let mut before = a.belief.clone().unwrap();
        before.update_supported(o).unwrap();
        control.update_supported(o).unwrap();
        a.observe(o).unwrap();
        let after = a.belief.as_ref().unwrap();
        assert!(aligned(&before, &control) && aligned(&before, after));
        if o.sequence == skip {
            continue;
        }
        let mut total = 0.;
        for (i, h) in control.hypotheses.iter_mut().enumerate() {
            h.weight *= after.hypotheses[i].weight / before.hypotheses[i].weight;
            total += h.weight;
        }
        for h in &mut control.hypotheses {
            h.weight /= total;
        }
    }
    insight::adjusted(
        positions.last().unwrap(),
        &control,
        a.insight.as_ref().unwrap(),
    )
    .unwrap()
}

#[test]
fn two_hearts_separates_prefix_and_single_omission() {
    let history: Vec<Observation> = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/two-hearts.json"
    ))
    .unwrap();
    assert!(replay_cuts(&history) > 10);
    let mut book = Notebook::default();
    let mut teacher = Agent::for_players("expert", 4, 0);
    for o in &history {
        teacher.observe_lesson(o, &mut book).unwrap();
    }
    let now = history.last().unwrap();
    let lesson = teacher.lesson_with_notes(now, &mut book).unwrap();
    let reading = lesson.reading.as_ref().unwrap();
    assert!(reading.from_count);
    assert_eq!(lesson.hands[0].stones, [1, 4, 6, 6, 8]);
    let top = |seq| {
        reading
            .steps
            .iter()
            .find(|s| s.sequence == seq)
            .unwrap()
            .before
            .hands[0]
    };
    near(reading.steps[0].before.hands[0], 1. / 42.);
    assert!(top(12) < 0.04 && top(13) > 0.26 && top(14) < 0.29 && top(15) > 0.41);
    assert!((0.41..0.42).contains(&reading.heard.hands[0]));
    assert!((0.48..0.49).contains(&lesson.hands[0].probability));
    let mut samples = 0;
    for test in lesson
        .analysis
        .as_ref()
        .unwrap()
        .tests
        .iter()
        .map(|q| serde_json::to_value(q).unwrap())
    {
        let b = match test["kind"].as_str().unwrap() {
            "ignore" => {
                let seq = test["sequence"].as_u64().unwrap();
                let alt = leave_one_out(&history, seq);
                for (k, p) in alt.probabilities().iter().enumerate() {
                    near(*p, test["probabilities"][k].as_f64().unwrap());
                }
                for (i, h) in lesson.hands.iter().enumerate() {
                    let mut hand = [0; 9];
                    for &s in &h.stones {
                        hand[s as usize] += 1;
                    }
                    let expected = alt
                        .hypotheses
                        .iter()
                        .find(|u| u.hand == hand)
                        .unwrap()
                        .weight;
                    near(expected, test["hands"][i].as_f64().unwrap());
                    if seq == 12 && i == 0 {
                        assert!((0.09..0.10).contains(&expected));
                    }
                }
                alt
            }
            "uncalibrated" => teacher.belief.clone().unwrap(),
            _ => continue,
        };
        samples += 1;
        let result = insight::evaluate(now, &b, teacher.insight.as_ref().unwrap(), teacher.budget);
        assert_eq!(test["spell"], Value::from(result.choice));
        for (k, v) in result.values.iter().enumerate() {
            if v.is_finite() {
                near(*v, test["values"][k].as_f64().unwrap());
            } else {
                assert!(test["values"][k].is_null());
            }
        }
    }
    assert_eq!(samples, 4);
}

#[test]
fn opening_has_no_observer_to_explain() {
    let o: Observation = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/dream-opening.json"
    ))
    .unwrap();
    let page = Agent::for_players("expert", 4, 496).lesson(&o).unwrap();
    assert!(page.reading.is_none() && page.clues.is_empty());
    assert!(page.analysis.unwrap().tests.iter().all(|p| {
        !matches!(
            serde_json::to_value(p).unwrap()["kind"].as_str(),
            Some("ignore" | "uncalibrated")
        )
    }));
}

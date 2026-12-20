//! Small counterfactuals on the *current* position. Preserve the evidence
//! already seen. Main probes change one thing at a time. The optional
//! joint check is attached to its parent. Retain scores for the same
//! choices so the player can compare any two, even if the winner is stable.
use super::signals;
use super::{Belief, Memory, Observation, turn};
use crate::insight::evaluate;
use serde::Serialize;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Question {
    CountOnly,
    Uncalibrated,
    Recount {
        /// None means the first entry in the ranked list of hands.
        stone: Option<usize>,
        before: f64,
        counted: f64,
    },
    KeepHit {
        after: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        extra_hp: Option<Box<ExtraHealth>>,
    },
    FreshScores,
    Unheard,
    MissMark,
    Ignore {
        sequence: u64,
        hands: Vec<f64>,
        probabilities: [f64; 9],
    },
    Health {
        seat: usize,
        hp: u8,
    },
    Score {
        seat: usize,
        score: u32,
    },
}

#[derive(Serialize)]
pub struct Probe {
    #[serde(flatten)]
    pub question: Question,
    pub spell: usize,
    pub values: [Option<f64>; 9],
    pub discretion: bool,
    /// Used only when the confidence curve starts from this exact recount.
    #[serde(skip)]
    pub(super) hit: Option<f64>,
}

/// A fourth corner of the comparison. The other three are the current
/// evaluation, the KeepHit probe and the separate one-heart health probe.
#[derive(Serialize)]
pub struct ExtraHealth {
    pub hp: u8,
    pub spell: usize,
    pub values: [Option<f64>; 9],
    pub discretion: bool,
}

/// An isolated change of one person's banked points. These reruns are
/// shown next to the all-zero trial, not offered as alternate policies.
#[derive(Serialize)]
pub struct ScoreReset {
    pub seat: usize,
    pub spell: usize,
    pub values: [Option<f64>; 9],
    pub discretion: bool,
}

fn comparable(before: &turn::Result, after: &turn::Result) -> bool {
    before.values[after.choice].is_finite()
        && before
            .values
            .iter()
            .zip(after.values)
            .all(|(v, w)| v.is_finite() == w.is_finite())
}

fn below_best(plan: &turn::Result) -> bool {
    plan.values
        .iter()
        .any(|&v| v > plan.values[plan.choice] + 1e-12)
}

pub(super) fn score_resets(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    depth: u32,
    original: &turn::Result,
    tests: &[Probe],
) -> Vec<ScoreReset> {
    // A collective reversal by itself says nothing about who caused it.
    // Only expand those cases. With just one non-zero score the existing
    // trial is already exactly the individual comparison.
    if !tests
        .iter()
        .any(|t| matches!(t.question, Question::FreshScores) && t.spell != original.choice)
        || o.players.iter().filter(|p| p.score > 0).count() < 2
    {
        return vec![];
    }
    let mut rows = Vec::with_capacity(o.players.len());
    for (seat, player) in o.players.iter().enumerate() {
        if player.score == 0 {
            continue;
        }
        let mut pos = o.clone();
        pos.players[seat].score = 0;
        let plan = evaluate(&pos, b, m, depth);
        // Never say "no individual reset changed the move" about an
        // incomplete set, e.g. a separate two-action feint comparison.
        if !comparable(original, &plan) {
            return vec![];
        }
        rows.push(ScoreReset {
            seat,
            spell: plan.choice,
            values: plan.values.map(|v| v.is_finite().then_some(v)),
            discretion: below_best(&plan),
        });
    }
    rows
}

pub(super) fn signal_tests(tests: &mut Vec<Probe>, data: &signals::Signals) {
    let full = data.states[signals::ALL];
    for (switch, question) in [
        (signals::SPOKEN, Question::Unheard),
        (signals::MISS, Question::MissMark),
    ] {
        let alt = data.states[signals::ALL ^ switch];
        if alt.spell != full.spell
            || alt
                .values
                .iter()
                .zip(full.values)
                .any(|(x, y)| x.zip(y).is_some_and(|(a, b)| (a - b).abs() > 1e-7))
        {
            tests.push(Probe {
                question,
                spell: alt.spell,
                values: alt.values,
                discretion: false,
                hit: None,
            });
        }
    }
}

pub(crate) struct Readings<'a> {
    /// Stable ranking from the complete posterior, independent of which cue we omit.
    pub ids: &'a [usize],
    pub raw: &'a Belief,
    pub count: Option<&'a Belief>,
}

pub(super) fn checks(
    o: &Observation,
    b: &Belief,
    sources: Readings<'_>,
    m: &Memory,
    depth: u32,
    original: &turn::Result,
    notes: &crate::lesson::Notebook,
) -> Vec<Probe> {
    let me = b.seat;
    let Readings {
        ids,
        raw,
        count: physical,
    } = sources;
    if original.values.iter().filter(|v| v.is_finite()).count() < 2 {
        return vec![];
    }
    let mut tests = vec![];
    let mut test = |question: Question, pos: &Observation, dist: &Belief| {
        let plan = evaluate(pos, dist, m, depth);
        // A special signal comparison uses a separate, two-arm model.
        // Never mix its values with the continuation planner's scores.
        if !comparable(original, &plan) {
            return;
        }
        if plan.choice != original.choice
            || original
                .values
                .iter()
                .zip(plan.values)
                .any(|(v, w)| v.is_finite() && (w - v).abs() > 1e-7)
        {
            tests.push(Probe {
                hit: (original.choice != 0 && matches!(question, Question::Recount { .. }))
                    .then(|| dist.probabilities()[original.choice]),
                question,
                spell: plan.choice,
                values: plan.values.map(|v| v.is_finite().then_some(v)),
                discretion: below_best(&plan),
            });
        }
    };
    if !std::ptr::eq(b, raw) && signals::differs(b, raw) {
        test(Question::Uncalibrated, o, raw);
    }
    for case in &notes.omissions {
        let adjusted = crate::insight::adjusted(o, &case.belief, m);
        let dist = adjusted.as_ref().unwrap_or(&case.belief);
        test(
            Question::Ignore {
                sequence: case.sequence,
                hands: ids.iter().map(|&i| dist.hypotheses[i].weight).collect(),
                probabilities: dist.probabilities(),
            },
            o,
            dist,
        );
    }
    if o.players.iter().any(|p| p.score > 0) {
        let mut pos = o.clone();
        for p in &mut pos.players {
            p.score = 0;
        }
        test(Question::FreshScores, &pos, b);
    }
    if let Some(count) = physical {
        test(Question::CountOnly, o, count);
        if let Some((after, tilt)) = super::readback::keeping_hit(b, count, original.choice) {
            // Use the same distribution twice. Changing the observation
            // upstream of calibration would also alter our read of the hand.
            let extra_hp = if o.players[me].hp < 6 {
                let mut pos = o.clone();
                pos.players[me].hp += 1;
                let plan = evaluate(&pos, &tilt, m, depth);
                comparable(original, &plan).then(|| {
                    Box::new(ExtraHealth {
                        hp: pos.players[me].hp,
                        spell: plan.choice,
                        values: plan.values.map(|v| v.is_finite().then_some(v)),
                        discretion: below_best(&plan),
                    })
                })
            } else {
                None
            };
            test(Question::KeepHit { after, extra_hp }, o, &tilt);
        }
        for (question, tilt) in super::readback::probes(b, count) {
            test(question, o, &tilt);
        }
    }
    // Use one-step changes, not a sweep for an arbitrary position where
    // a reversal happens. Holding HP and points separate matters at ties.
    let n = o.players.len();
    for i in 0..n {
        let seat = (me + i) % n;
        let player = &o.players[seat];
        if i == 0 || player.hp <= 3 {
            let hp = if player.hp < 6 { player.hp + 1 } else { 5 };
            let mut pos = o.clone();
            pos.players[seat].hp = hp;
            test(Question::Health { seat, hp }, &pos, b);
        }
        let secured = player.score + player.secret_count as u32;
        // Cross the closest actual scoring boundary when one point will
        // do it: a knockout needs 5 banked, survival alone needs 7.
        let alt = match secured {
            4 | 6 if o.round > 1 => Some(player.score + 1),
            5.. if player.score > 0 => Some(player.score - 1),
            _ => None,
        };
        if let Some(score) = alt {
            let mut pos = o.clone();
            pos.players[seat].score = score;
            test(Question::Score { seat, score }, &pos, b);
        }
    }
    tests
}

#[cfg(test)]
mod tests {
    use crate::{Agent, insight, lesson::Notebook};
    use magician_engine::{Action, Game};

    #[test]
    fn same_score_different_seats_change_only_one_decision() {
        // Exercise 1. Both we and the next player have four points and
        // one secret. Preserve the original reading as we change the score.
        let seed = 17807;
        let mut game = Game::new(4, seed, 0).unwrap();
        let mut tutor = Agent::for_players("expert", 4, seed);
        let mut notes = Notebook::default();
        let mut actors: Vec<_> = ["hard", "expert", "easy", "normal"]
            .iter()
            .enumerate()
            .map(|(i, v)| Agent::for_players(v, 4, seed + i as u64))
            .collect();
        while game.sequence < 82 {
            tutor
                .observe_lesson(&game.observe(Some(0)), &mut notes)
                .unwrap();
            for (seat, agent) in actors.iter_mut().enumerate() {
                agent.observe(&game.observe(Some(seat))).unwrap();
            }
            let seat = game.turn;
            let choice = actors[seat].decide(&game.observe(Some(seat))).unwrap();
            game.step(seat, choice.action).unwrap();
        }
        let o = game.observe(Some(0));
        assert_eq!(o.turn, 0);
        for p in &o.players[..2] {
            assert_eq!((p.score, p.secret_count), (4, 1));
        }
        let page = tutor.lesson_with_notes(&o, &mut notes).unwrap();
        assert_eq!(page.action, Some(Action::Cast { spell: 7 }));
        let rows = page.analysis.unwrap().score_resets;
        assert_eq!(rows.len(), 4);
        let m = tutor.insight.as_deref().unwrap();
        let b = insight::adjusted(&o, tutor.belief.as_ref().unwrap(), m).unwrap();
        for (i, row) in rows.iter().enumerate() {
            let mut copy = o.clone();
            copy.players[i].score = 0;
            let actual = insight::evaluate(&copy, &b, m, tutor.budget);
            assert_eq!(row.seat, i);
            assert_eq!(row.spell, if i == 1 { 8 } else { 7 });
            assert_eq!(row.spell, actual.choice);
            assert_eq!(
                row.values,
                actual.values.map(|v| v.is_finite().then_some(v))
            );
            assert!(!row.discretion);
        }
        assert_eq!(tutor.decide(&o).unwrap().action, page.action.unwrap());
    }
}

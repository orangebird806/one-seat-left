//! When one guess reverses the recommendation, try several intermediate
//! beliefs. Re-run the whole policy at every point: the best continuations,
//! pruning and the decision to hide a clue can all change discontinuously.
use super::{
    Belief, Memory, Observation,
    questions::{Probe, Question},
    readback::Event,
    revisit::Repeat,
    turn,
};
use crate::insight::evaluate;
use serde::Serialize;

#[derive(Serialize)]
pub struct Confidence {
    /// None is the most likely complete hand in the current lesson.
    pub stone: Option<usize>,
    /// The old *conditional* repeat forecast instead of a count-only anchor.
    pub earlier: bool,
    /// In order from the alternative guess to the current guess.
    pub points: Vec<Point>,
}

#[derive(Serialize)]
pub struct Point {
    pub probability: f64,
    /// Chance of landing the original recommendation at THIS belief.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit: Option<f64>,
    pub spell: usize,
    pub values: [Option<f64>; 9],
    pub discretion: bool,
}

impl Point {
    fn new(
        probability: f64,
        b: &Belief,
        plan: &turn::Result,
        original: &turn::Result,
    ) -> Option<Self> {
        if original
            .values
            .iter()
            .zip(plan.values)
            .any(|(x, y)| x.is_finite() != y.is_finite())
            || !plan.values[plan.choice].is_finite()
        {
            return None;
        }
        Some(Self {
            probability,
            hit: (original.choice != 0).then(|| b.probabilities()[original.choice]),
            spell: plan.choice,
            values: plan.values.map(|x| x.is_finite().then_some(x)),
            discretion: plan
                .values
                .iter()
                .any(|&x| x > plan.values[plan.choice] + 1e-12),
        })
    }
}

struct Span<'a> {
    event: Event,
    stone: Option<usize>,
    alternative: f64,
    recount: Option<&'a Probe>,
}

fn chosen<'a>(
    b: &Belief,
    original: &turn::Result,
    probes: &'a [Probe],
    repeat: Option<&Repeat>,
) -> Option<Span<'a>> {
    // The second-copy forecast is particularly useful if even counting
    // alone no longer restores the conditional odds from the preceding turn.
    if let Some(r) = repeat
        && r.secret == 0
        && r.pair > 1e-8
        && r.conditional < 1. - 1e-8
        && (r.conditional - b.probabilities()[r.spell]).abs() >= 0.1
        && original.values[r.spell].is_finite()
    {
        return Some(Span {
            event: Event::Holds(r.spell),
            stone: Some(r.spell),
            alternative: r.conditional,
            recount: None,
        });
    }
    let s = original.choice;
    let options = probes.iter().filter_map(|q| {
        let Question::Recount {
            stone,
            before,
            counted,
        } = q.question
        else {
            return None;
        };
        if q.spell == s || (before - counted).abs() < 0.06 || counted.min(1. - counted) < 1e-8 {
            return None;
        }
        let change =
            (original.values[s] - original.values[q.spell]) + (q.values[q.spell]? - q.values[s]?);
        if change < 0.004 {
            return None;
        }
        Some((stone, counted, change, q))
    });
    // Prefer a whole hand with a material effect. Do not build a separate
    // grid for every spell in a single lesson.
    let (stone, alternative, _, anchor) = options.max_by(|x, y| {
        x.0.is_none()
            .cmp(&y.0.is_none())
            .then_with(|| x.2.total_cmp(&y.2))
    })?;
    let event = match stone {
        Some(s) => Event::Holds(s),
        None => Event::Exact(
            b.hypotheses
                .iter()
                .rev()
                .max_by(|x, y| x.weight.total_cmp(&y.weight))?
                .hand,
        ),
    };
    Some(Span {
        stone,
        event,
        alternative,
        recount: Some(anchor),
    })
}

pub(super) fn sample(
    o: &Observation,
    b: &Belief,
    m: &Memory,
    depth: u32,
    original: &turn::Result,
    probes: &[Probe],
    repeat: Option<&Repeat>,
) -> Option<Confidence> {
    let Span {
        stone,
        event,
        alternative,
        recount,
    } = chosen(b, original, probes, repeat)?;
    let mass = event.split(b);
    let current = mass[1];
    if mass[0].min(mass[1]) < 1e-8 {
        return None;
    }
    let point = |p: f64| {
        let dist = event.rescale(b, mass, [1. - p, p]);
        let plan = evaluate(o, &dist, m, depth);
        Point::new(p, &dist, &plan, original)
    };
    // Reuse the actual re-solve. Restoring the other side with 1-p instead
    // of its independently summed mass can change discrete audience samples
    // even when the two unconditional scores agree to machine precision.
    let earlier = recount.is_none();
    let first = if let Some(q) = recount {
        Point {
            probability: alternative,
            hit: q.hit,
            spell: q.spell,
            values: q.values,
            discretion: q.discretion,
        }
    } else {
        point(alternative)?
    };
    let last = Point::new(current, b, original, original)?;
    let keep_choice = first.spell == last.spell;
    if keep_choice && (!earlier || first.discretion == last.discretion) {
        return None;
    }
    let mut points = vec![first];
    for step in 1..4 {
        points.push(point(
            alternative + (current - alternative) * step as f64 / 4.,
        )?);
    }
    points.push(last);
    // Spend at most four extra evaluations around the last observed
    // switch. Report discrete samples, never a unique critical threshold.
    for _ in 0..4 {
        let j = points.windows(2).rposition(|w| {
            if keep_choice {
                w[0].discretion != w[1].discretion
            } else {
                w[0].spell != w[1].spell
            }
        })?;
        let (x, y) = (points[j].probability, points[j + 1].probability);
        if (x - y).abs() <= 0.018 {
            break;
        }
        points.insert(j + 1, point((x + y) * 0.5)?);
    }
    Some(Confidence {
        stone,
        earlier,
        points,
    })
}

#[cfg(test)]
mod tests {
    use crate::{Agent, insight, lesson::Notebook};
    use magician_engine::Observation;

    #[test]
    fn the_two_heart_samples_match_independent_odds_updates() {
        let views: Vec<Observation> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/two-hearts.json"
        )))
        .unwrap();
        let mut agent = Agent::for_players("expert", 4, 0);
        let mut notes = Notebook::default();
        for o in &views {
            agent.observe_lesson(o, &mut notes).unwrap();
        }
        let o = views.last().unwrap();
        let before = agent.clone().decide(o).unwrap();
        let l = agent.lesson_with_notes(o, &mut notes).unwrap();
        let a = l.analysis.unwrap();
        let s = a.confidence.unwrap();
        assert!(s.stone.is_none() && !s.earlier);
        assert_eq!(s.points.first().unwrap().spell, 8);
        assert_eq!(s.points.last().unwrap().spell, 1);
        let m = agent.insight.as_deref().unwrap();
        let b = insight::adjusted(o, agent.belief.as_ref().unwrap(), m).unwrap();
        let mut exact = [0; 9];
        for &k in &l.hands[0].stones {
            exact[k as usize] += 1
        }
        let p = l.hands[0].probability;
        for row in s.points {
            // Multiply the odds of just the one complete hand, then
            // normalize the entire posterior. No group rescaler used.
            let odds = (row.probability / (1. - row.probability)) / (p / (1. - p));
            let mut dist = b.clone();
            dist.hypotheses
                .iter_mut()
                .find(|h| h.hand == exact)
                .unwrap()
                .weight *= odds;
            let total = dist.hypotheses.iter().map(|h| h.weight).sum::<f64>();
            for h in &mut dist.hypotheses {
                h.weight /= total;
            }
            let plan = insight::evaluate(o, &dist, m, agent.budget);
            assert_eq!(row.spell, plan.choice);
            for (v, q) in row.values.iter().zip(plan.values) {
                assert_eq!(v.is_some(), q.is_finite());
                if let Some(x) = v {
                    assert!((*x - q).abs() < 1e-6);
                }
            }
        }
        let after = agent.decide(o).unwrap();
        assert_eq!(before.action, after.action);
        assert_eq!(before.probabilities, after.probabilities);
    }
}

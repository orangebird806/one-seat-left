//! Reuse the original chance tree for every shorter turn. For each allowed
//! length, take the maximum *after* observing a roll or an owl face. A
//! successful full-length route is retained only under the original policy.
use super::{End, Leaf, Payout, Table};
use serde::Serialize;

pub(super) const MAX: usize = 5;

#[derive(Clone, Copy)]
pub(super) struct Backed {
    pub caps: [f64; MAX],
    pub without: [f64; 9],
}

impl Backed {
    pub const fn fixed(value: f64) -> Self {
        Self {
            caps: [value; MAX],
            without: [value; 9],
        }
    }
}

/// Caps are absolute counts of spells from the root, starting at one.
/// Every span entering this node has the same mass. Its leaves carry the
/// optimal conditional values already backed up from its child decisions.
pub(super) fn backup(
    leaves: &[Leaf],
    spans: &[(usize, usize); 9],
    scores: &[f64; 9],
    depth: usize,
) -> Backed {
    // A restriction concerns our remaining casts only. Alternatives later
    // in the turn are still free to adapt to rolls and secret reveals.
    let mut best = Backed::fixed(scores[0]);
    for (spell, &(start, end)) in spans.iter().enumerate().skip(1) {
        if start == end {
            continue;
        }
        let mut mass = 0.;
        let mut totals = Backed::fixed(0.);
        for l in &leaves[start..end] {
            mass += l.chance;
            for (i, v) in totals.caps.iter_mut().enumerate().skip(depth) {
                *v += l.chance * l.limits.caps[i];
            }
            for (v, limit) in totals.without.iter_mut().zip(l.limits.without) {
                *v += l.chance * limit;
            }
        }
        debug_assert!(mass > 0.);
        for i in depth..MAX {
            best.caps[i] = best.caps[i].max(totals.caps[i] / mass);
        }
        for k in 0..9 {
            if k != spell {
                best.without[k] = best.without[k].max(totals.without[k] / mass);
            }
        }
    }
    best
}

#[derive(Serialize)]
pub struct Finish {
    pub spells: Vec<u8>,
    /// Unconditional probability, from the current decision before a cast.
    pub chance: f64,
    pub clear: bool,
    /// First die values observed on this route. May also require a particular
    /// reveal, a successful guess or another event. Empty when not rolled.
    pub dice: Vec<u8>,
    /// Absolute seats knocked out by damage on a strike (not a hand clear).
    pub targets: Vec<usize>,
    pub gain: u8,
    /// A knockout can also hand a *different* player the match.
    /// Empty means nobody crossed eight on this route. Keep the route
    /// mass intact when dice produce several possible final HP totals.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub awards: Vec<Award>,
}

#[derive(Serialize)]
pub struct Award {
    pub chance: f64,
    pub die: u8,
    pub payout: Payout,
}

pub(super) fn add(routes: &mut Vec<Finish>, l: &Leaf, seat: usize, table: &Table) {
    if !matches!(l.end, End::Strike | End::Clear) {
        return;
    }
    let p = l.ending.expect("terminal board");
    let clear = l.end == End::Clear;
    let route = l.play.map(|x| x.spell as u8);
    let len = route.iter().position(|&s| s == 0).unwrap_or(MAX);
    let spells = &route[..len];
    debug_assert!(len > 0 && spells.windows(2).all(|p| p[0] <= p[1]));
    let (gain, hp) = p.payout(0, true, clear);
    let targets: Vec<_> = (1..p.n)
        .filter(|&i| !clear && hp[i] == 0)
        .map(|i| (seat + i) % p.n)
        .collect();
    let idx = routes.iter().position(|r| {
        r.clear == clear && r.spells == spells && r.targets == targets && r.gain == gain[0]
    });
    let row = if let Some(i) = idx {
        &mut routes[i]
    } else {
        routes.push(Finish {
            spells: spells.to_vec(),
            chance: 0.,
            clear,
            dice: vec![],
            targets,
            gain: gain[0],
            awards: vec![],
        });
        routes.last_mut().unwrap()
    };
    row.chance += l.chance;
    let die = l.play[0].die;
    if (0..p.n).any(|i| p.score[i] + gain[i] >= 8) {
        let payout = Payout::at(p, table, seat, true, clear);
        debug_assert!(!payout.winners.is_empty());
        // Table::settle returns f32, e.g. one third of a shared win.
        let fraction = f64::from(payout.winners.contains(&seat)) / payout.winners.len() as f64;
        debug_assert!((l.value - fraction).abs() < 1e-7);
        if let Some(award) = row
            .awards
            .iter_mut()
            .find(|z| z.die == die && z.payout == payout)
        {
            award.chance += l.chance;
        } else {
            row.awards.push(Award {
                chance: l.chance,
                die,
                payout,
            });
        }
    }
    if die > 0 && !row.dice.contains(&die) {
        row.dice.push(die);
        row.dice.sort_unstable();
    }
}

#[cfg(test)]
mod tests {
    use crate::{Agent, insight, insight::teaching::Book};
    use magician_engine::{Action, Game, Observation};

    fn compare(agent: &mut Agent, o: &Observation) {
        let l = agent.lesson(o).unwrap();
        let a = l.analysis.unwrap();
        let m = agent.insight.as_deref().unwrap();
        let raw = agent.belief.as_ref().unwrap();
        let effective = insight::adjusted(o, raw, m);
        let b = effective.as_ref().unwrap_or(raw);
        for k in 1..=8 {
            let mut book = Book {
                test_omit: Some(k),
                probing: true,
                ..Default::default()
            };
            let limited = insight::evaluate_with::<true>(o, b, m, agent.budget, &mut book);
            for line in &a.lines {
                let expected = limited.values[line.spell];
                assert!(
                    (line.without_follow[k] - expected).abs() < 1e-9,
                    "omit {k} on {}",
                    line.spell
                );
            }
        }
        for k in 1..=5 {
            let mut book = Book {
                test_cap: Some(k as u8),
                probing: true,
                ..Default::default()
            };
            let limited = insight::evaluate_with::<true>(o, b, m, agent.budget, &mut book);
            for line in &a.lines {
                let expected = limited.values[line.spell];
                assert!(
                    (line.limits[k - 1] - expected).abs() < 1e-9,
                    "cap {k} on {}",
                    line.spell
                );
                assert!(line.value + 1e-9 >= expected);
            }
        }
    }

    #[test]
    fn all_horizons_match_forced_stop_after_any_reveal() {
        for n in 2..=5 {
            for seed in 0..3 {
                let mut g = Game::new(n, 8107 + seed, n - 1).unwrap();
                g.players[n - 1].hp = 2 + seed as u8;
                g.players[0].hp = 1 + 2 * seed as u8;
                g.players[1].score = 6;
                let mut agent = Agent::for_players("expert", n, 0);
                compare(&mut agent, &g.observe(Some(n - 1)));
            }
        }
    }

    #[test]
    fn two_hearts_has_two_distinct_finishes_from_the_same_opening() {
        let history: Vec<Observation> = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/two-hearts.json"
        ))
        .unwrap();
        let mut player = Agent::for_players("expert", 4, 0);
        for o in &history {
            player.observe(o).unwrap();
        }
        let o = history.last().unwrap();
        compare(&mut player, o);
        let l = player.lesson(o).unwrap();
        assert_eq!(l.action, Some(Action::Cast { spell: 1 }));
        assert_eq!(l.hands[0].stones, [1, 4, 6, 6, 8]);
        assert!((l.hands[0].counted.unwrap() - 1. / 42.).abs() < 1e-9);
        let a = l.analysis.unwrap();
        let first = a.lines.iter().find(|x| x.spell == 1).unwrap();
        // Keep the unusual owl outcome, not just the most likely route.
        // Four sixes are visible. A fifth under the owl rules out double snow.
        let mut mass = 0.;
        for dragon in first.branches.iter().filter(|b| b.hit == Some(true)) {
            assert_eq!(dragon.follow.unwrap().spell, 4);
            assert!((dragon.next.iter().map(|b| b.chance).sum::<f64>() - 1.).abs() < 1e-9);
            let mut exception = false;
            for owl in dragon.next.iter().filter(|b| b.hit == Some(true)) {
                assert!(owl.secret > 0);
                if owl.secret == 6 {
                    exception = true;
                    assert_eq!(owl.follow.unwrap().spell, 8);
                    assert_eq!(owl.follow.unwrap().alternative.unwrap().spell, 5);
                    continue;
                }
                assert_eq!(owl.follow.unwrap().spell, 6);
                let snow = owl.next.iter().find(|b| b.hit == Some(true)).unwrap();
                assert_eq!(snow.follow.unwrap().spell, 6);
                let again = snow.next.iter().find(|b| b.hit == Some(true)).unwrap();
                let chance = dragon.chance * owl.chance * snow.chance * again.chance;
                if dragon.die == 3 {
                    assert!(again.follow.is_none() && again.next.is_empty());
                    assert_eq!(again.payout.as_ref().unwrap().gains, [4, 0, 1, 2]);
                } else {
                    assert_eq!(again.follow.unwrap().spell, 8);
                    let final_cast = again.next.iter().find(|b| b.hit == Some(true)).unwrap();
                    assert_eq!(final_cast.payout.as_ref().unwrap().gains, [4, 0, 0, 0]);
                    mass += chance * final_cast.chance;
                }
            }
            assert!(exception);
        }
        let paths = &first.finishes;
        assert!((paths[0].chance - mass).abs() < 1e-9);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0].spells, [1, 4, 6, 6, 8]);
        assert_eq!(paths[0].dice, [1, 2]);
        assert!(paths[0].clear);
        assert!((paths[0].chance - l.hands[0].probability * 2. / 3.).abs() < 1e-8);
        assert_eq!(paths[1].spells, [1, 4, 6, 6]);
        assert_eq!(paths[1].dice, [3]);
        assert_eq!(paths[1].targets, [1]);
        assert!(paths.iter().all(|p| p.gain == 4));
        let leaders = (0..5)
            .map(|i| {
                a.lines
                    .iter()
                    .max_by(|x, y| x.limits[i].total_cmp(&y.limits[i]))
                    .unwrap()
                    .spell
            })
            .collect::<Vec<_>>();
        assert_eq!(leaders, [8, 4, 1, 1, 1]);
    }
}

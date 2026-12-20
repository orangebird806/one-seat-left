//! One hidden sample per new public layout. Select only on the opening
//! observation and the pre-action planner. Never feed observed reactions
//! or results into the explanation. Each line is one independent deal.
use super::{Action, Agent, Game, Rng, Table, play};

pub(super) fn audit(limit: usize, first: u64, complete: bool) {
    let table = Table::load(include_bytes!("../../../../models/round4/round-equity.bin")).unwrap();
    let mut eligible = 0;
    let mut pairs = 0;
    let mut dreams = 0;
    for seed in first..first + 1_000_000 {
        let mut g = Game::new(4, seed, 0).unwrap();
        g.record_events = false;
        g.events.clear();
        let o = g.observe(Some(0));
        let held: Vec<_> = o.players[1..]
            .iter()
            .map(|p| p.hand.as_ref().unwrap().iter().filter(|&&s| s == 3).count())
            .collect();
        if held.iter().sum::<usize>() != 2 {
            continue;
        }
        pairs += 1;
        let mut agent = Agent::for_players("expert", 4, 20);
        if agent.decide(&o).unwrap().action != (Action::Cast { spell: 3 }) {
            continue;
        }
        dreams += 1;
        let l = agent.lesson(&o).unwrap();
        let a = l.analysis.unwrap();
        let v = a.signals.unwrap().states;
        let alternative = v[5].spell;
        if a.initial != 3 || v[7].spell != 3 || alternative == 3 {
            continue;
        }
        assert!((1..=8).contains(&alternative));
        assert!((l.probabilities[3] - 5. / 21.).abs() < 1e-8);
        let forecast = [
            v[7].values[3],
            v[7].values[alternative],
            v[5].values[3],
            v[5].values[alternative],
        ]
        .map(Option::unwrap);
        // Independent of the engine's shuffle. Paired copies keep the
        // exact same RNG state, future deck and hidden stones.
        let mut rng = Rng(seed ^ 0xf124_a307_27e1_9763);
        let mut mixed = ["expert", "easy", "normal", "hard"];
        rng.shuffle(&mut mixed[1..]);
        let bot_seed = rng.next();
        eligible += 1;
        let mut record = serde_json::json!({
            "examined":seed-first+1, "pairs":pairs, "dreams":dreams, "alternative":alternative,
            "split":!held.contains(&2),"forecast":forecast
        });
        if complete {
            // A second sample on disjoint seeds. Extend the ordinary arms only.
            let branch = a
                .lines
                .iter()
                .find(|x| x.spell == 3)
                .unwrap()
                .branches
                .iter()
                .find(|b| b.hit == Some(false))
                .unwrap();
            let guesses = &branch.echo.as_ref().unwrap().cues;
            record["heard"] = super::complete::listeners(&g, bot_seed, guesses);
            for (key, levels) in [("blood", ["expert"; 4]), ("guests", mixed)] {
                let arms = [3, alternative]
                    .map(|s| super::complete::finish(g.clone(), bot_seed, s as u8, &table, levels));
                record[key] = serde_json::json!(arms);
            }
        } else {
            let blood = [
                (3, false),
                (alternative, false),
                (3, true),
                (alternative, true),
            ]
            .map(|(s, quiet)| play(g.clone(), bot_seed, s as u8, quiet, &table, ["expert"; 4]));
            let guests =
                [3, alternative].map(|s| play(g.clone(), bot_seed, s as u8, false, &table, mixed));
            record["blood"] = serde_json::json!(blood);
            record["guests"] = serde_json::json!(guests);
        }
        println!("{record}");
        if eligible == limit {
            return;
        }
    }
    panic!("too few opening deals");
}

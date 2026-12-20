"""Small deterministic checks for the rating, promotion and intervention tools."""
import gzip
import itertools
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import audit_bluff
import calibrate
import defense
import fair_bound
import game_effect
import hiding_effect
import intervention
import ladder
import matchups
import rating
from replay_rows import ReplayRows
import results
import validate


class BatchTests(unittest.TestCase):
    def test_no_partial_result_or_overwrite(self):
        with tempfile.TemporaryDirectory() as base:
            path = Path(base)/"scores.gz"
            with self.assertRaises(InterruptedError), results.records(path) as stream:
                print("partial", file=stream)
                raise InterruptedError()
            self.assertFalse(path.exists())
            with results.records(path) as stream:
                print("complete", file=stream)
            with self.assertRaises(FileExistsError), results.records(path):
                pass
            self.assertEqual(gzip.decompress(path.read_bytes()), b"complete\n")

    def test_restart_matches_inputs_and_job(self):
        with tempfile.TemporaryDirectory() as base, patch.dict(os.environ, MAGICIAN_EVAL_SCRATCH=base):
            exe = Path(base)/"arena"
            model = Path(base)/"observer.bin"
            exe.write_bytes(b"build")
            model.write_bytes(b"A")
            env = {"TM_OBSERVER": str(model)}
            with patch.object(Path, "glob", return_value=[]):
                first = results.Restart(exe, env)
                self.assertEqual(first.batch({"seed": 1}, lambda: b"score"), b"score")
                second = results.Restart(exe, env)
                self.assertEqual(second.batch({"seed": 1}, lambda: self.fail("reran")), b"score")
                self.assertEqual(second.batch({"seed": 2}, lambda: b"new"), b"new")
                model.write_bytes(b"B")
                self.assertNotEqual(results.Restart(exe, env).root, first.root)
                model.write_bytes(b"A")
                exe.write_bytes(b"rebuild")
                self.assertNotEqual(results.Restart(exe, env).root, first.root)
                second.clear()
                self.assertFalse(any(first.root.iterdir()))


class ReplayRowsTests(unittest.TestCase):
    @staticmethod
    def data(n):
        return [sys.executable, "-c", f"import sys; sys.stdout.buffer.write(bytes(range({n})))"]

    def test_byte_exact_in_both_cache_modes(self):
        commands = [self.data(96), self.data(24)]
        expected = np.concatenate([np.arange(n, dtype=np.uint8) for n in (96, 24)]).reshape(-1, 4)
        for limit in (0, 25, 4096):
            data = ReplayRows(commands, 4, limit, chunk_rows=5)
            self.assertEqual(len(data), 30)
            self.assertLessEqual(data.cached_bytes, limit)
            self.assertEqual(data.chunks is not None, limit == 4096)
            actual = np.concatenate(list(data.arrays(group=3)))
            np.testing.assert_array_equal(actual, expected)
            shuffled = np.concatenate(list(data.arrays(seed=7, group=2)))
            again = np.concatenate(list(data.arrays(seed=7, group=4)))
            np.testing.assert_array_equal(shuffled, again)
            self.assertCountEqual(map(tuple, expected), map(tuple, shuffled))

    def test_rejects_invalid_encoder_output(self):
        for count in (0, 7):
            with self.assertRaises(ValueError):
                ReplayRows([self.data(count)], 4, 1024)
        with self.assertRaises(subprocess.CalledProcessError):
            ReplayRows([[sys.executable, "-c", "raise SystemExit(7)"]], 4, 1024)


class RatingTests(unittest.TestCase):
    def test_patterns_cover_all_cyclic_orderings_exactly_once(self):
        for n, patterns in rating.PATTERNS.items():
            seen = set()
            for pattern in patterns:
                rotations = {pattern[k:] + pattern[:k] for k in range(n)}
                self.assertTrue(seen.isdisjoint(rotations))
                seen.update(rotations)
            all_layouts = {"".join(x) for x in itertools.product("ab", repeat=n) if len(set(x)) == 2}
            self.assertEqual(seen, all_layouts)

    def test_every_candidate_and_disjoint_seeds(self):
        ranges, candidates = [], set()
        for stage in ladder.STANDARD:
            pairs, size, seed = calibrate.batches(stage)
            end = seed
            for n, a, b in pairs:
                self.assertNotIn(a, rating.ANCHORS)
                self.assertIn(b, rating.ANCHORS)
                candidates.add((n, a))
                end += size//n
                self.assertEqual(size % (n*len(rating.PATTERNS[n])), 0)
            ranges.append((seed, end))
        expected = set(itertools.product(range(2, 6), ladder.ELIGIBLE - set(rating.ANCHORS)))
        self.assertEqual(expected, candidates)
        self.assertFalse({ladder.EXPERT, ladder.HARD, rating.ANCHORS[0]} & ladder.ELIGIBLE)
        self.assertEqual(len(calibrate.FINE), 16)
        self.assertEqual(len(ladder.ELIGIBLE), 503)
        ranges.sort()
        for a, b in zip(ranges, ranges[1:]):
            self.assertLessEqual(a[1], b[0])

    def test_elo_and_multiplicities(self):
        # Each A seat is worth twice a B seat. All seating arrangements imply
        # exactly the same Elo gap, even with ties and an uneven number of seats.
        for n, patterns in rating.PATTERNS.items():
            jobs = list(rating.series([(n, "A", "B")], 240, 72, 1))
            self.assertEqual(sum(j["games"] for j in jobs), 240)
            expected_seed = 72
            rows = []
            for layout, job in zip(patterns, jobs, strict=True):
                self.assertEqual(job["seed"], expected_seed)
                expected_seed += job["games"]//n
                a, b = layout.count("a"), layout.count("b")
                share = 2*a/(2*a+b)
                rows.append(dict(a="A", b="B", layout=layout, shares=np.full(64, share)))
            values, cov = rating.fit(rows, ["B", "A"])
            self.assertAlmostEqual(values[0], 0.)
            self.assertAlmostEqual(values[1], 400*math.log10(2))
            self.assertTrue(np.allclose(cov, 0.))
            for row in rows:
                row["b"] = rating.ANCHORS[0]
            result = ladder.against(rows, np.zeros(len(rating.ANCHORS)))
            self.assertAlmostEqual(result.score, values[1])
            self.assertAlmostEqual(result.gradient[0], 1.)
            self.assertEqual(result.games, 64*n*len(rows))

    def test_overlapping_seeds_are_rejected(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name)/"data.jsonl.gz"
            with gzip.open(path, "wt") as f:
                for seed in (10, 11):
                    print(json.dumps(dict(a="A", b="B", seed=seed, layout="ab", shares=[.5, 1.])), file=f)
            with self.assertRaises(ValueError):
                rating.read([path])

    def test_shared_anchor_covariance_is_not_double_counted(self):
        r = ladder.Rating(105., 4., np.array([1., .5]), 10)
        top = ladder.Rating(302., 9., np.array([0., 1.5]), 30)
        cov = np.array([[0., 0.], [0., 500.]])
        self.assertAlmostEqual(ladder.uncertainty(cov, r, top, 1/3), math.sqrt(5.))

    def test_normal_targets_previous_expert_even_when_new_expert_changes(self):
        def fake(score):
            return ladder.Rating(score, 0., np.zeros(1), 200)

        for high in (1300., 2200.):
            estimates = {"apprentice-v2": fake(0.), "r3": fake(1096.4),
                         ladder.EXPERT: fake(high), "blend-5": fake(530.),
                         "blend-5.7": fake(548.), "blend-6": fake(556.)}
            with patch.object(ladder, "scores", return_value=(estimates, np.zeros((1, 1)))):
                data = ladder.report({"4": []})
            self.assertEqual(data["4"]["targets"], {"normal": 1548.2})
            self.assertEqual(validate.lineups(data)["4"],
                             dict(easy="apprentice-v2", normal="blend-5.7",
                                  hard="r3", expert="expectimax-v4"))


class ValidationTests(unittest.TestCase):
    def test_hiding_control_keeps_the_reader_and_the_feint(self):
        for variant in matchups.ALL_POLICIES:
            policy = hiding_effect.unmasked(variant)
            self.assertIn("signal:feint:", policy)
            self.assertTrue(matchups.ALL_POLICIES[variant].endswith(policy))
            self.assertTrue(policy.startswith(("owl:", "signal:", "exposure-", "evidence-")))
        self.assertEqual(hiding_effect.unmasked("cautious"), matchups.RESTRAINED)
        for name in ["selective", "targeted", "expected"]:
            self.assertEqual(hiding_effect.unmasked(name), matchups.LEARNED)
        protocol = dict(hiding_groups=hiding_effect.GROUPS,
                        tests={k: list(validate.jobs(k)) for k in validate.STAGES})
        jobs = list(hiding_effect.cases(protocol))
        self.assertEqual(sum(job["games"] for _, job in jobs), 103200)

    def test_hiding_comparison_pairs_whole_deals_within_orders(self):
        stats = dict(actions=11, ordinary_choices=8, concealed=2)
        parts = [(np.array([24, 48]), np.array([12, 36]), stats),
                 (np.array([0, 24]), np.array([12, 36]), stats)]
        ans = hiding_effect.compare(parts, np.random.default_rng(7), 7, 1000)
        self.assertEqual(ans["games"], 16)
        self.assertEqual(ans["changed_fraction"], .25)
        self.assertEqual(ans["gain"], 0.)
        self.assertEqual(ans["simultaneous95"], [0., 0.])

    def test_finite_game_cycle_and_pure_guarantee(self):
        cycle = np.array([[.5, 0., 1.], [1., .5, 0.], [0., 1., .5]])
        value, strategy = matchups.maximin(cycle)
        self.assertAlmostEqual(value, .5)
        np.testing.assert_allclose(strategy, [1/3]*3)
        value, strategy = matchups.maximin(np.vstack([cycle, [.6]*3]))
        self.assertAlmostEqual(value, .6)
        np.testing.assert_allclose(strategy, [0., 0., 0., 1.])

    def test_table_profiles_share_deals_between_candidates_only(self):
        end = 0
        for column in matchups.TABLES:
            cases = list(matchups.jobs(column))
            for _, items in itertools.groupby(cases, key=lambda item: item[1]["seed"]):
                rows = dict(items)
                self.assertEqual(set(rows), set(matchups.POLICIES))
                self.assertEqual(len({tuple(j["policies"][1:]) for j in rows.values()}), 1)
                self.assertEqual(len({j["games"] for j in rows.values()}), 1)
                job = rows["ordinary"]
                self.assertGreaterEqual(job["seed"], end)
                self.assertEqual(job["games"] % 4, 0)
                end = job["seed"]+job["games"]//4

    def test_interleaved_seats_never_split_one_deal(self):
        row = dict(job=dict(games=20, policies=["p", "q", "q", "q"]), seconds=1,
                   shares=[.25]*4, blocks=[[.25]*4]*5,
                   stats=[dict(casts=25, actions=40, hits=20, nanos=3000, obs_nanos=4500)])
        stats = validate.estimate([row], np.random.default_rng(0), 2, reps=400)
        self.assertEqual(stats["deals"], 5)
        self.assertEqual(stats["simultaneous95"], [.25, .25])
        self.assertEqual(stats["total_per_policy"], dict(p=.25, q=.75))
        self.assertLess(stats["hoeffding_lower95"], .25)
        self.assertEqual(stats["hit"], .8)

    def test_paired_matrix_preserves_perfectly_correlated_changes(self):
        # Identical responses on every deal have zero paired variation even
        # if the outcome itself is very noisy.
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            for column in matchups.TABLES:
                with gzip.open(matchups.file(path, column), "xt") as f:
                    for name, case in matchups.jobs(column, 48):
                        values = [0., .5]*(case["games"]//8)
                        print(json.dumps(dict(candidate=name, **case, shares=values)), file=f)
            result = matchups.analyze(path, 48)
        self.assertAlmostEqual(result["empirical_maximin"]["value"], .25)
        self.assertAlmostEqual(result["empirical_minimax_regret"]["shortfall"], 0.)
        for scores in result["mean_paired_se"].values():
            self.assertEqual(set(scores.values()), {0.})

    def test_matchup_selection_uses_paired_error_then_worst_shortfall(self):
        means = dict(a=.42, b=.419, c=.417, d=.418)
        errors = dict(a=dict(a=0., b=.002, c=.002, d=.002))
        gaps = dict(a=.05, b=.02, c=.01, d=.02)
        result = matchups.select(means, errors, gaps)
        self.assertEqual(result["within_one_paired_se"], ["a", "b", "d"])
        self.assertEqual(result["chosen"], "b")
        errors["a"]["b"] = 0.
        self.assertEqual(matchups.select(means, errors, gaps)["chosen"], "d")

    def test_dragon_control_preserves_all_other_choices(self):
        rows = set()
        for label in matchups.ALL_POLICIES:
            speaker, trust, guard = audit_bluff.policies(label)
            self.assertEqual(speaker.replace("feint:", ""), guard)
            self.assertEqual(guard.replace("guard-aware", "mix"), trust)
            self.assertNotIn("signal:", speaker)
            rows.add((speaker, trust, guard))
        self.assertEqual(len(rows), len(matchups.ALL_POLICIES))

    def test_followup_uses_same_orders_and_deals(self):
        self.assertFalse(matchups.POLICIES.keys() & matchups.ADDITIONAL.keys())
        for column in matchups.TABLES:
            def agendas(additional=False, **options):
                return {(j["seed"], j["games"], tuple(j["policies"][1:]))
                        for _, j in matchups.jobs(column, additional=additional, **options)}
            self.assertEqual(agendas(False), agendas(True))
            self.assertEqual(agendas(), agendas(stable=True))
            self.assertEqual(agendas(), agendas(threats=True))

    def test_discouraging_a_dragon_does_not_necessarily_help_the_caller(self):
        def case(chosen, improves):
            result = dict(ordinary=dict(caller=0., target=1.),
                          ignore=dict(caller=0., target=1., reply=1),
                          feint=dict(caller=float(improves), target=0., reply=4))
            return dict(chosen=chosen, branches=dict.fromkeys(intervention.LISTENERS, result))
        sources = [([case(True, True), case(False, False)], {})]
        selected = audit_bluff.impacts(sources, True)["trust"]
        forced = audit_bluff.impacts(sources, False)["trust"]
        self.assertEqual(selected["better_than_both_controls"], 1)
        self.assertEqual(selected["deters_dragon_without_improving"], 0)
        self.assertEqual(forced["deters_dragon_without_improving"], 1)
        self.assertEqual(forced["remaining_share"]["feint"], .5)

    def test_independent_protocol(self):
        end = 0
        games = 0
        for stage in validate.STAGES:
            for job in validate.jobs(stage):
                n = len(job["policies"])
                self.assertEqual(job["games"] % n, 0)
                self.assertGreaterEqual(job["seed"], end)
                end = job["seed"] + job["games"]//n
                games += job["games"]
        self.assertEqual(games, 596400)
        self.assertEqual(len({j["label"] for s in validate.STRESS for j in validate.jobs(s)}), 18)
        lineups = list(validate.jobs("signals"))
        styles = sorted(next(j for j in lineups if j["label"] == "deceptive_mix")["policies"][1:])
        for job in lineups:
            if job["label"] == "changing_styles":
                parts = [p.removeprefix("change:").split(">") for p in job["policies"][1:]]
                self.assertEqual(sorted(a for a,b in parts), styles)
                self.assertEqual(sorted(b for a,b in parts), styles)
                self.assertTrue(all(a != b for a,b in parts))
        self.assertEqual(len(validate.opponent_settings()["contenders"]["FEINTS"]), 4)
        self.assertEqual(len(validate.opponent_settings()["signals"]["FEINTS"]), 4)
        self.assertEqual(len(list(validate.jobs("ladder"))), 4*math.comb(4, 2))

    def test_whole_match_effect_counts_untouched_games_and_third_party_wins(self):
        job = dict(policies=["expert", "b", "c", "d"], games=12, seed=40, paired_calls=True)
        cases = [dict(offset=0, seed=41, sequence=15, ordinary=6, enabled=[0], disabled=[1]),
                 dict(offset=2, seed=41, sequence=49, ordinary=7, enabled=[2, 3], disabled=[0])]
        row = dict(job=job, paired_calls=cases, label="example", stats=[dict(intentional_dragons=3)],
                   blocks=[[.25]*4, [.25, .25, .375, .125], [.25]*4], shares=[.25, .25, .2916667, .2083333])
        effects = game_effect.summarize([("test", row)], reps=400)
        self.assertEqual(effects["caller"]["simultaneous95"], [0., 0.])
        self.assertEqual(effects["caller_gains"], 1)
        self.assertEqual(effects["caller_losses"], 1)
        self.assertEqual(effects["affected"], 2)
        self.assertAlmostEqual(effects["frequency"], 1/6)
        self.assertAlmostEqual(effects["next"]["change_per_game"], -1/12)
        self.assertAlmostEqual(effects["others"]["change_per_game"], 1/12)
        self.assertAlmostEqual(effects["disabled_share"], .25)
        cases[1]["offset"] = 0
        with self.assertRaises(AssertionError):
            game_effect.summarize([("test", row)], reps=100)

    def test_matches_without_calls_have_identical_controls(self):
        row = dict(label="none", paired_calls=[], shares=[.25]*4, blocks=[[.25]*4],
                   job=dict(policies=["expectimax-v4", "x", "x", "x"], games=4, seed=1, paired_calls=True),
                   stats=[dict(intentional_dragons=0)])
        effects = game_effect.summarize([("test", row)], reps=100)
        self.assertEqual(effects["enabled_share"], effects["disabled_share"])
        self.assertIsNone(effects["caller"]["ci95"])

    def test_paired_deal_with_cancelling_effects(self):
        def action(v):
            return dict(caller=v, reply=1)

        rows = []
        for i in range(20):
            for change in (0, 1):
                example = dict(feint=action(change), ordinary=action(1-change), ignore=action(0))
                rows.append(dict(seed=i, branches={"trust": example}))
        source = [(rows, dict(matches=100))]
        result = intervention.paired_effect(source, "trust", "outcome", np.random.default_rng(4), reps=500)
        self.assertEqual(result["mean"], 0.)
        self.assertEqual(result["se"], 0.)
        self.assertEqual(result["simultaneous95"], [0., 0.])

    def test_minimum_regret_over_fixed_rates(self):
        # Increasing suspicion costs one honest win but recovers two
        # against a systematic bluffer. For an interior mixture the best
        # setting can differ from the one at either endpoint.
        rows = []
        for j, feint in enumerate([False, True, True]):
            labels = [int(feint == (i >= 3)) for i in range(len(defense.PRIOR))]
            rows.append(dict(seed=1+j, seq=1, hp=2, feint=feint, prior=defense.PRIOR,
                             outcomes=[[.2, 1, 0, y] for y in labels]))
        totals = defense.analyze(rows, 1000)
        self.assertEqual(totals["forced"]["cases"], 2)
        self.assertEqual(totals["rates"][0]["per_1000_gain_over_trust"][3], -1.)
        self.assertEqual(totals["rates"][-1]["per_1000_gain_over_trust"][3], 1.)
        self.assertEqual(totals["rates"][-2]["per_1000_regret"], [0.]*7)
        self.assertEqual(totals["max_fixed_mix_regret_per_1000"], [1.]*7)

    def test_fair_deal_lower_bound_constructs_only_legal_hands(self):
        self.assertEqual(len(fair_bound.HANDS), 628)
        self.assertEqual(len(fair_bound.GUESSES), 124)
        self.assertEqual(sum(math.prod(math.comb(i, j) for i, j in zip(fair_bound.DECK, h))
                             for h in fair_bound.HANDS), math.comb(36, 5))
        self.assertEqual(sum(v for _, _, v in fair_bound.deals(fair_bound.BAG)), math.comb(32, 5))
        self.assertTrue(all(h[3] >= 1 and h[0]+h[1] == 0 for h in fair_bound.GUESSES))
        self.assertEqual(fair_bound.attacks((0, 1, 1, 2, 1, 0), 0), (0, 4, 1, 3))
        self.assertTrue(5.58e-14 < float(fair_bound.bound()) < 5.59e-14)
        self.assertTrue(4.21e-9 < float(fair_bound.bound(0)) < 4.22e-9)

    def test_all_damage_faces_against_explicit_dice(self):
        for d in range(4):
            for dragon in range(-1, d):
                for damage in [(0, 0, 0, 0), (1, 3, 2, 0), (3, 0, 2, 1), (4, 1, 4, 5), (6, 0, 0, 1)]:
                    expected = 0
                    for hit, *miss in itertools.product([1, 2, 3], repeat=d+1):
                        losses = list(damage)
                        for j, roll in enumerate(miss):
                            losses[j] += roll
                        if dragon != -1:
                            for j in range(4):
                                if j != dragon:
                                    losses[j] += hit
                        expected += max(losses) < 6
                    self.assertEqual(fair_bound.dice(d, damage, dragon), expected)


if __name__ == "__main__":
    unittest.main()

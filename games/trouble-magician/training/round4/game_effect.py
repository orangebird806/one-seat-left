"""Effect of enabling the expert's selective dragon call for an entire match.

One focal seat. A match that has no such call has zero effect. Once the
full policy elects to feint, the arena forks at that state. The control
replaces *all* such calls by that same planner's ordinary move. Everyone
else (including the caller's opponents) continues with their own policy.
This estimates a change in an already identified table mix, not the effect
on a population of humans who may adapt over successive matches.
"""
from collections import Counter
import numpy as np

SEED = 707891
ROLES = ("caller", "next", "others")


def track(job):
    return len(job["policies"]) == 4 and job["policies"][0] in ("expectimax-v4", "expert")


def shares(winners):
    """Twelfths, for exact aggregation of all possible tie splits."""
    assert 1 <= len(winners) <= 4 and len(set(winners)) == len(winners)
    assert all(0 <= seat < 4 for seat in winners)
    result = np.zeros(4, dtype=np.int64)
    result[winners] = 12//len(winners)
    return result


def summarize(records, reps):
    rng = np.random.default_rng(SEED)
    games = affected = 0
    by_table = {}
    totals = np.zeros((2, 3), dtype=np.int64)
    changes = np.zeros((reps, 3))
    won = lost = 0
    actual = 0.
    end = 0
    for stage, row in records:
        job = row["job"]
        assert track(job) and job["paired_calls"] and job["seed"] >= end
        count = job["games"]
        blocks = np.asarray(row["blocks"])
        assert blocks.shape == (count//4, 4) and count % 4 == 0
        end = job["seed"] + count//4
        games += count
        actual += count*row["shares"][0]
        label = stage+"/"+row["label"]
        table = by_table.setdefault(label, dict(games=0, affected=0, caller_twelfths=0))
        table["games"] += count
        cases = row["paired_calls"]
        calls = row["stats"][0]["intentional_dragons"]
        assert len(cases) <= calls and bool(calls) == bool(cases)
        table["affected"] += len(cases)
        affected += len(cases)
        seen = set()
        by_seed = {}
        for case in cases:
            seed, offset = case["seed"], case["offset"]
            assert job["seed"] <= seed < end and 0 <= offset < 4
            assert 0 <= case["sequence"] < 20000 and 2 <= case["ordinary"] <= 8
            assert (seed, offset) not in seen
            seen.add((seed, offset))
            score = np.stack([shares(case[key]) for key in ("enabled", "disabled")])
            # A recorded factual win must be present in the original block.
            delta, left = by_seed.setdefault(seed, (np.zeros(3, dtype=np.int64),
                                                  np.rint(48*blocks[seed-job["seed"]])))
            left -= score[0]
            assert min(left) >= 0
            roles = np.column_stack([score[:, 0], score[:, 1], score[:, 2:].sum(1)])
            totals += roles
            diff = roles[0]-roles[1]
            delta += diff
            won += int(diff[0] > 0)
            lost += int(diff[0] < 0)
            table["caller_twelfths"] += int(diff[0])
        # Resample all four rotations together and preserve the number
        # of deals at each fixed opponent ordering, including zero effects.
        if by_seed:
            hist = Counter(tuple(delta) for delta, _ in by_seed.values())
            hist[(0, 0, 0)] += len(blocks)-len(by_seed)
            values = np.array(list(hist), dtype=float)
            freqs = np.array(list(hist.values()))
            changes += rng.multinomial(len(blocks), freqs/len(blocks), size=reps) @ values
    assert games > 0 and np.all(totals.sum(1) == 12*affected)
    result = dict(games=games, affected=affected, frequency=affected/games,
                  caller_gains=won, caller_losses=lost, caller_unchanged=affected-won-lost,
                  bootstrap_seed=SEED, replicates=reps, by_table=by_table)
    q = .025/len(ROLES)
    for k, role in enumerate(ROLES):
        on, off = totals[:, k]/12
        samples = changes[:, k]/(12*games)
        result[role] = dict(enabled_in_affected=on, disabled_in_affected=off,
                            change_per_game=(on-off)/games,
                            ci95=np.quantile(samples, [.025, .975]).tolist() if affected else None,
                            simultaneous95=np.quantile(samples, [q, 1-q]).tolist() if affected else None)
    result["enabled_share"] = actual/games
    result["disabled_share"] = actual/games-result["caller"]["change_per_game"]
    return result

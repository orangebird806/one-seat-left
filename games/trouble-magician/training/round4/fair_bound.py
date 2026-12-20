"""A constructive four-player lower bound under independent uniform shuffles.

The strategy never needs to see its hand or the future dice. The scorekeeper
counts an event sufficient against even a fully informed coalition. This is
not a claim about the deployed bot, its actual win rate, or any PRNG.
"""
from fractions import Fraction
from functools import lru_cache
from itertools import product
from math import comb, prod

DECK = tuple(range(1, 9))
HANDS = tuple(h for h in product(*(range(min(c, 5)+1) for c in DECK)) if sum(h) == 5)
GUESSES = tuple(h for h in HANDS if h[:2] == (0, 0) and h[3] >= 1)
# Preceding actors must start without owls. Healing spells (3 and 8)
# can be pooled since no healing is needed for our sufficient event.
BAG = (1, 2, 5, 6, 7, 3+8)
BEFORE = tuple(h for h in product(*(range(min(c, 5)+1) for c in BAG)) if sum(h) == 5)


@lru_cache(None)
def deals(bag):
    result = []
    for h in BEFORE:
        ways = prod(comb(c, k) for c, k in zip(bag, h))
        if ways:
            left = tuple(c-k for c, k in zip(bag, h))
            result.append((h, left, ways))
    return tuple(result)


def dice(d, damage, dragon):
    """One latent die per predecessor's possible dragon backfire, and one
    for the only possible successful dragon. Both may occur in one turn.
    All other misses cost just 1, so covering a die also covers those.
    """
    count = 0
    for roll in ((1, 2, 3) if dragon >= 0 else (0,)):
        ways = 1 if dragon >= 0 else 3  # no hit means any latent die works
        for seat, points in enumerate(damage):
            loss = points + roll*(seat != dragon)
            if seat < d:
                ways *= max(0, min(3, 5-loss))
            elif loss > 5:
                ways = 0
        count += ways
    return count


def attacks(h, seat):
    """Worst incoming damage before our first turn, excluding dragon dice."""
    _, ghost, lightning, left, right, _ = h
    return tuple(ghost*(j != seat) + (lightning+left)*(j == (seat+1) % 4)
                 + (lightning+right)*(j == (seat-1) % 4) for j in range(4))


@lru_cache(None)
def conditions():
    """Sufficient-event probabilities for d preceding players, 0 <= d <= 3.
    Grouping the other seats and undealt stones together is valid by
    exchangeability. Earlier refills do not alter anyone's initial hand.
    """
    totals = [0]*4

    def visit(d, bag, damage, dragon, ways):
        faces = dice(d, damage, dragon)
        if not faces:
            # More predecessors can only add damage and possible backfires.
            return
        # All four owls remain. Count hands with at least one, no 1 or 2.
        pool = 36 - 5*d - bag[0] - bag[1]
        good = comb(pool, 5) - comb(pool-4, 5)
        totals[d] += ways*good*faces
        if d < 3:
            for h, rest, mult in deals(bag):
                damage_after = tuple(a+b for a, b in zip(damage, incoming[d][h]))
                visit(d+1, rest, damage_after, d if h[0] else dragon, ways*mult)

    incoming = [{h: attacks(h, d) for h in BEFORE} for d in range(3)]
    visit(0, BAG, (0, 0, 0, 0), -1, 1)
    return tuple(Fraction(totals[d], 3**(d+1) * prod(comb(36-5*i, 5) for i in range(d+1)))
                 for d in range(4))


def stages():
    # As starter, try the concrete hand 4,5,6,7,8. Otherwise, on reaching
    # the first turn, privately pick one of GUESSES uniformly and play it
    # in sorted order. One or more owls precede every damaging spell.
    result = [Fraction(4*5*6*7*8, comb(36, 5))]
    for p in conditions()[1:]:
        # An earlier clear starts a new round with strictly fewer players
        # in front of us. The choice to clear may depend on *our* hand.
        result.append(p*min(Fraction(1, len(GUESSES)), *result))
    return tuple(result)


def bound(distance=3):
    assert 0 <= distance <= 3
    values = stages()
    return values[distance]*values[3]


if __name__ == "__main__":
    print("d  favorable_deals_and_dice  stage_lower_bound  match_lower_bound")
    for d, (p, v) in enumerate(zip(conditions(), stages())):
        print(d, p, f"{float(v):.10g}", f"{float(bound(d)):.10g}")
    print(f"{len(GUESSES)} possible guessed hands as a nonstarter")
    print(f"{bound()} = {float(bound()):.10g}")

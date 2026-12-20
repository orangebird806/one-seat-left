//! Fourth-generation opponent inference and win-share planning.
pub mod awareness;
pub mod calibration;
pub mod disguise;
pub mod equity;
pub mod feint;
pub mod four;
mod history;
mod motives;
mod net;
pub mod observer;
mod opportunities;
pub mod physical;
pub mod population;
mod private;
pub mod reach;
pub mod reader;
pub mod response;
mod sequence;
pub mod signal;
pub(crate) mod teaching;
mod trace;
pub mod turn;
pub mod value;
pub use history::History;

use crate::belief::Belief;
use magician_engine::Observation;
use std::sync::OnceLock;

// One immutable instance per model in the process. A saved seat only owns
// its version and evidence, so no room embeds a second copy of the weights.
fn opponent_model(n: usize) -> &'static observer::Observer {
    static GENERAL: OnceLock<observer::Observer> = OnceLock::new();
    static FOUR: OnceLock<observer::Observer> = OnceLock::new();
    if n == 4 {
        FOUR.get_or_init(|| {
            observer::Observer::load(include_bytes!(
                "../../../../models/round4/observer-four.bin"
            ))
            .expect("embedded four-seat observer")
        })
    } else {
        GENERAL.get_or_init(|| {
            observer::Observer::load(include_bytes!(
                "../../../../models/round4/observer-general.bin"
            ))
            .expect("embedded general observer")
        })
    }
}

fn general_value() -> &'static awareness::Multi {
    static MODEL: OnceLock<awareness::Multi> = OnceLock::new();
    MODEL.get_or_init(|| {
        awareness::Multi::load(include_bytes!(
            "../../../../models/round4/value-general.bin"
        ))
        .expect("embedded general value model")
    })
}

fn four_value() -> &'static reach::Model {
    static MODEL: OnceLock<reach::Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        reach::Model::load(include_bytes!("../../../../models/round4/value-four.bin"))
            .expect("embedded four-seat value model")
    })
}

fn value_model(n: usize) -> &'static dyn value::Evaluator {
    if n == 4 {
        four_value()
    } else {
        general_value()
    }
}

fn mixed_table() -> &'static population::Profiles {
    static TABLE: OnceLock<population::Profiles> = OnceLock::new();
    TABLE.get_or_init(|| {
        population::Profiles::load(include_bytes!("../../../../models/round4/profile-four.bin"))
            .expect("embedded mixed-table round equity")
    })
}

fn mixed_value() -> &'static population::Adaptive {
    static MODEL: OnceLock<population::Adaptive> = OnceLock::new();
    MODEL.get_or_init(|| {
        population::Adaptive::load(include_bytes!("../../../../models/round4/mixed-four.bin"))
            .expect("embedded mixed-table value model")
    })
}

fn correction() -> &'static calibration::Model {
    static MODEL: OnceLock<calibration::Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        calibration::Model::load(include_bytes!(
            "../../../../models/round4/residual-four.bin"
        ))
        .expect("embedded four-seat posterior calibration")
    })
}

fn feint_models() -> &'static [feint::Model; 4] {
    static MODELS: OnceLock<[feint::Model; 4]> = OnceLock::new();
    MODELS.get_or_init(|| {
        [
            include_bytes!("../../../../models/round4/feint-1.bin"),
            include_bytes!("../../../../models/round4/feint-2.bin"),
            include_bytes!("../../../../models/round4/feint-3.bin"),
            include_bytes!("../../../../models/round4/feint-4.bin"),
        ]
        .map(|raw| feint::Model::load(raw).expect("embedded dragon feint model"))
    })
}

fn equity_table() -> &'static equity::Table {
    static MODEL: OnceLock<equity::Table> = OnceLock::new();
    MODEL.get_or_init(|| {
        equity::Table::load(include_bytes!("../../../../models/round4/round-equity.bin"))
            .expect("embedded round equity")
    })
}

fn options(n: usize) -> observer::Options {
    observer::Options {
        bluff: if n == 4 { 0.04 } else { 0. },
        contextual: n == 4,
        timeline: n == 4 && correction().needs_timeline(),
        ..Default::default()
    }
}

/// Both the search and the probabilities in the public decision use these
/// same weights. Never feed the residual back into the next observation.
pub(crate) fn adjusted(o: &Observation, b: &Belief, m: &observer::Memory) -> Option<Belief> {
    (o.players.len() == 4 && o.phase == magician_engine::Phase::Playing).then(|| {
        let mut posterior = calibration::adjust(o, b, m, correction(), 1.);
        calibration::preserve_dragon(m, b, &mut posterior);
        posterior
    })
}

pub(crate) fn observe(
    b: &mut Belief,
    m: &mut observer::Memory,
    o: &Observation,
    record: Option<&mut Vec<crate::belief::Hypothesis>>,
) -> Result<(), String> {
    let n = o.players.len();
    m.observe_recorded(b, o, opponent_model(n), options(n), record)
}

pub(crate) fn evaluate(
    o: &Observation,
    b: &Belief,
    m: &observer::Memory,
    depth: u32,
) -> turn::Result {
    evaluate_with::<false>(o, b, m, depth, &mut teaching::Book::default())
}

fn policy_limits(depth: u32) -> turn::Limits {
    turn::Limits {
        depth: depth.clamp(1, 5) as u8,
        threshold: 0.01,
        reveal: 0.12,
        cutoff: 0.025,
        follow_reveal: true,
    }
}

// The teaching run records the same tree; no explanation participates in
// scoring. RECORD is false in every playable policy, including the arena.
fn evaluate_with<const RECORD: bool>(
    o: &Observation,
    b: &Belief,
    m: &observer::Memory,
    depth: u32,
    book: &mut teaching::Book,
) -> turn::Result {
    let n = o.players.len();
    let limits = policy_limits(depth);
    let table = equity_table();
    // No seat descriptor, policy ID or actual hidden face is used.
    let field = (n == 4)
        .then(|| population::Readings::from_memory(b, m))
        .filter(|mix| mix.mean() < 0.68)
        .map(|mix| table.with_readings(mixed_table(), mix));
    let model: &dyn value::Evaluator = if field.is_some() {
        mixed_value()
    } else {
        value_model(n)
    };
    let chosen = field.as_ref().unwrap_or(table);
    if RECORD {
        book.table = Some(chosen.clone());
    }
    let mut result = turn::run::<RECORD>(o, b, &m.history, chosen, model, limits, book);
    if RECORD {
        book.initial = result.choice;
    }
    // A teaching intervention compares the planner's estimates alone.
    // Listener-specific tie-breaking is displayed separately, never added
    // to the win-share estimates.
    if n != 4 || RECORD && book.probing {
        return result;
    }
    // First compare close, playable alternatives. The feint forecast must
    // compare against the ordinary move we would actually make at this table.
    disguise::table_recorded(
        o,
        b,
        m,
        opponent_model(n),
        &mut result,
        (0.012, disguise::Audience::LikelyByStakes),
        if RECORD {
            Some(&mut book.audience)
        } else {
            None
        },
    );
    if let Some(estimate) = feint::assess(o, b, m, table, &result, feint_models()) {
        if RECORD {
            if estimate.advisable() {
                book.feint = Some((result.choice, estimate));
            } else {
                book.declined = Some((result.choice, estimate));
            }
        }
        signal::consider(&mut result, estimate);
    }
    result
}

#[cfg(test)]
mod tests;

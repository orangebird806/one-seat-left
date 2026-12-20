//! Research entrants, including named historical policies with their published budgets.
use magician_ai::insight::{
    calibration,
    equity::Table,
    feint,
    four::Four,
    observer, population, turn,
    value::{Evaluator, Value},
};
use magician_ai::{
    Agent, Version,
    insight::reader::{Memory, Options, Reader},
    neural::{self, Network},
    policy,
};
use magician_engine::{Action, Observation, Phase};
use std::sync::OnceLock;

fn feint_models() -> &'static [feint::Model] {
    static NETS: OnceLock<Vec<feint::Model>> = OnceLock::new();
    NETS.get_or_init(|| {
        let paths = std::env::var_os("TM_FEINTS").expect("set TM_FEINTS");
        std::env::split_paths(&paths)
            .map(|path| feint::Model::load(&std::fs::read(path).unwrap()).unwrap())
            .collect()
    })
}

fn calibrator() -> &'static calibration::Model {
    static MODEL: OnceLock<calibration::Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        let path = std::env::var("TM_CALIBRATION").expect("set TM_CALIBRATION");
        calibration::Model::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn second_reader() -> &'static observer::Observer {
    static MODEL: OnceLock<observer::Observer> = OnceLock::new();
    MODEL.get_or_init(|| {
        if let Ok(path) = std::env::var("TM_OBSERVER") {
            observer::Observer::load(&std::fs::read(path).unwrap()).unwrap()
        } else {
            observer::Observer::load(include_bytes!("../../../../models/round4/observer-v2.bin"))
                .unwrap()
        }
    })
}

fn candidate_reader() -> &'static observer::Observer {
    static MODEL: OnceLock<observer::Observer> = OnceLock::new();
    MODEL.get_or_init(|| {
        let path = std::env::var("TM_OBSERVER3").expect("set TM_OBSERVER3 to a candidate file");
        observer::Observer::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn student_reader() -> &'static observer::Observer {
    static MODEL: OnceLock<observer::Observer> = OnceLock::new();
    MODEL.get_or_init(|| {
        let path = std::env::var("TM_STUDENT").expect("set TM_STUDENT to an inverse-play model");
        observer::Observer::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn four_value(index: usize) -> &'static Four {
    static V: [OnceLock<Four>; 3] = [const { OnceLock::new() }; 3];
    V[index - 1].get_or_init(|| {
        let var = ["TM_FOUR", "TM_FOUR_B", "TM_FOUR_C"][index - 1];
        let path = std::env::var(var).expect("set TM_FOUR[_B/C] to a candidate file");
        Four::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn multi_value() -> &'static magician_ai::insight::awareness::Multi {
    static V: OnceLock<magician_ai::insight::awareness::Multi> = OnceLock::new();
    V.get_or_init(|| {
        let path = std::env::var("TM_MULTI").expect("set TM_MULTI to a candidate file");
        magician_ai::insight::awareness::Multi::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn aware_value() -> &'static magician_ai::insight::awareness::Aware {
    static V: OnceLock<magician_ai::insight::awareness::Aware> = OnceLock::new();
    V.get_or_init(|| {
        let path = std::env::var("TM_AWARE").expect("set TM_AWARE to a candidate file");
        magician_ai::insight::awareness::Aware::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn profiles() -> &'static population::Profiles {
    static V: OnceLock<population::Profiles> = OnceLock::new();
    V.get_or_init(|| {
        let path = std::env::var("TM_PROFILES").expect("set TM_PROFILES to a conditional table");
        if path == "neutral" {
            return population::Profiles::neutral(equity());
        }
        population::Profiles::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn population_value() -> &'static population::Model {
    static V: OnceLock<population::Model> = OnceLock::new();
    V.get_or_init(|| {
        let path = std::env::var("TM_POPULATION").expect("set TM_POPULATION to a network");
        population::Model::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn adaptive_value() -> &'static population::Adaptive {
    static V: OnceLock<population::Adaptive> = OnceLock::new();
    V.get_or_init(|| {
        let path = std::env::var("TM_ADAPTIVE").expect("set TM_ADAPTIVE to a network");
        population::Adaptive::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn wide_value() -> &'static magician_ai::insight::four::All {
    static V: OnceLock<magician_ai::insight::four::All> = OnceLock::new();
    V.get_or_init(|| {
        let path = std::env::var("TM_WIDE").expect("set TM_WIDE to a candidate file");
        magician_ai::insight::four::All::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn second_value() -> &'static Value {
    static V: OnceLock<Value> = OnceLock::new();
    V.get_or_init(|| match std::env::var("TM_VALUE2") {
        Ok(path) => Value::load(&std::fs::read(path).unwrap()).unwrap(),
        _ => Value::load(include_bytes!("../../../../models/round4/value-v2.bin")).unwrap(),
    })
}

fn value_model() -> &'static Value {
    static V: OnceLock<Value> = OnceLock::new();
    V.get_or_init(|| match std::env::var("TM_VALUE") {
        Ok(path) => Value::load(&std::fs::read(path).unwrap()).unwrap(),
        _ => Value::load(include_bytes!("../../../../models/round4/value-v1.bin")).unwrap(),
    })
}

fn stakes() -> &'static Table {
    static BASE: OnceLock<Table> = OnceLock::new();
    BASE.get_or_init(|| {
        let path = std::env::var("TM_STAKES").expect("set TM_STAKES");
        Table::load(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn equity() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        Table::load(include_bytes!("../../../../models/round4/round-equity.bin")).unwrap()
    })
}

pub fn reader() -> &'static Reader {
    static R: OnceLock<Reader> = OnceLock::new();
    R.get_or_init(|| {
        Reader::load(include_bytes!("../../../../models/round4/reader-v1.bin")).unwrap()
    })
}

#[derive(Clone, Copy)]
enum Continuation {
    Original,
    Second,
    Four(usize),
    Wide,
    Aware,
    Reply,
    Reach,
    Split,
    Multi,
    EarlierReach,
    EarlierAware,
    EarlierMulti,
}

impl Continuation {
    fn value(self) -> &'static dyn Evaluator {
        use magician_ai::insight::awareness::{Aware, Multi};
        match self {
            Self::Original => value_model(),
            Self::Second => second_value(),
            Self::Four(i) => four_value(i),
            Self::Wide => wide_value(),
            Self::Aware => aware_value(),
            Self::Reply => {
                use magician_ai::insight::response::Reply;
                static BASE: OnceLock<Reply> = OnceLock::new();
                BASE.get_or_init(|| {
                    let path = std::env::var("TM_REPLY").expect("set TM_REPLY");
                    Reply::load(&std::fs::read(path).unwrap()).unwrap()
                })
            }
            Self::EarlierReach => {
                use magician_ai::insight::reach::Model;
                static BASE: OnceLock<Model> = OnceLock::new();
                BASE.get_or_init(|| {
                    let path = std::env::var("TM_REACH_ALT").expect("set TM_REACH_ALT");
                    Model::load(&std::fs::read(path).unwrap()).unwrap()
                })
            }
            Self::Reach => {
                use magician_ai::insight::reach::Model;
                static BASE: OnceLock<Model> = OnceLock::new();
                BASE.get_or_init(|| {
                    let path = std::env::var("TM_REACH").expect("set TM_REACH");
                    Model::load(&std::fs::read(path).unwrap()).unwrap()
                })
            }
            Self::Split => {
                use magician_ai::insight::reach::Split;
                static BASE: OnceLock<Split> = OnceLock::new();
                BASE.get_or_init(|| {
                    let path = std::env::var("TM_SPLIT").expect("set TM_SPLIT");
                    Split::load(&std::fs::read(path).unwrap()).unwrap()
                })
            }
            Self::Multi => multi_value(),
            Self::EarlierAware => {
                static BASE: OnceLock<Aware> = OnceLock::new();
                BASE.get_or_init(|| {
                    let path = std::env::var("TM_AWARE_ALT").expect("set TM_AWARE_ALT");
                    Aware::load(&std::fs::read(path).unwrap()).unwrap()
                })
            }
            Self::EarlierMulti => {
                static BASE: OnceLock<Multi> = OnceLock::new();
                BASE.get_or_init(|| {
                    let path = std::env::var("TM_MULTI_ALT").expect("set TM_MULTI_ALT");
                    Multi::load(&std::fs::read(path).unwrap()).unwrap()
                })
            }
        }
    }
}

pub struct Entry {
    closing: Option<Box<Entry>>,
    pub observer: Option<observer::Options>,
    continuation: Continuation,
    pub tells: bool,
    pub learned_feint: bool,
    pub bait: bool,
    pub vary: f64,
    pub conceal: f64,
    pub audience: Option<magician_ai::insight::disguise::Audience>,
    /// Positive: use the adaptive estimator below this estimated fraction
    /// of search players. Negative: use an older generalist as a control.
    pub route: f32,
    pub stakes: bool,
    pub adjust: f64,
    pub preserve_dragon: bool,
    pub adaptive: bool,
    pub split_field: bool,
    pub candidate: bool,
    student: bool,
    legacy_listener: bool,
    pub search: Option<turn::Limits>,
    pub version: Version,
    pub budget: u32,
    pub model: Option<Network>,
    pub preferences: Option<policy::Weights>,
    pub read: Option<Options>,
    pub retry: Option<u8>,
}

impl Entry {
    fn reader(&self, listener: bool) -> &'static observer::Observer {
        if self.student && !(listener && self.legacy_listener) {
            student_reader()
        } else if self.candidate {
            candidate_reader()
        } else {
            second_reader()
        }
    }

    pub fn new(name: &str, n: usize) -> Self {
        let mut out = Self {
            closing: None,
            observer: None,
            continuation: Continuation::Original,
            tells: false,
            learned_feint: false,
            bait: false,
            vary: 0.,
            conceal: 0.,
            audience: None,
            route: 0.,
            stakes: false,
            adjust: 0.,
            preserve_dragon: false,
            adaptive: false,
            split_field: false,
            candidate: false,
            student: false,
            legacy_listener: false,
            search: None,
            version: Version::Champion3,
            budget: 5,
            model: None,
            preferences: None,
            read: None,
            retry: None,
        };
        if let Some(spec) = name.strip_prefix("change:") {
            let (early, late) = spec.split_once('>').expect("two play styles required");
            assert!(!late.contains('>') && !early.starts_with("change:"));
            let mut e = Self::new(early, n);
            e.closing = Some(Box::new(Self::new(late, n)));
            return e;
        }
        if let Some(spec) = name.strip_prefix("bait:") {
            assert_eq!(n, 4);
            let mut e = Self::new(spec, n);
            e.bait = true;
            return e;
        }
        if let Some(spec) = name.strip_prefix("stakes:") {
            let mut e = Self::new(spec, n);
            e.stakes = true;
            return e;
        }
        if let Some(spec) = name
            .strip_prefix("student:")
            .or_else(|| name.strip_prefix("student-old:"))
        {
            let mut e = Self::new(spec, n);
            assert!(e.candidate && n == 4);
            e.student = true;
            e.legacy_listener = name.starts_with("student-old:");
            return e;
        }
        if let Some(spec) = name.strip_prefix("evidence-") {
            let (settings, spec) = spec.split_once(':').unwrap();
            let params: Vec<f64> = settings
                .split('-')
                .map(|v| v.parse::<f64>().unwrap() / 1000.)
                .collect();
            let mut e = Self::new(spec, n);
            assert!(e.candidate && n == 4 && params.len() == 3);
            assert!(params[0] > 0. && params[1..].iter().all(|x| (0. ..=1.).contains(x)));
            let opt = e.observer.as_mut().unwrap();
            opt.power = params[0];
            opt.noise = params[1];
            opt.forget = params[2];
            return e;
        }
        if let Some(spec) = name.strip_prefix("shared-") {
            let (p, spec) = spec.split_once(':').unwrap();
            let mut e = Self::new(spec, n);
            assert!(e.candidate && n == 4);
            let amount = p.parse::<f64>().unwrap() / 100.;
            assert!((0. ..1.).contains(&amount));
            e.observer.as_mut().unwrap().shared = amount;
            return e;
        }
        if let Some(spec) = name.strip_prefix("exposure-") {
            let (p, spec) = spec.split_once(':').unwrap();
            let mut e = Self::new(spec, n);
            assert!(e.candidate && n == 4);
            let amount = p.parse::<f64>().unwrap() / 100.;
            assert!((0. ..=2.).contains(&amount));
            e.observer.as_mut().unwrap().exposure = amount;
            return e;
        }
        if let Some(spec) = name.strip_prefix("adjust-") {
            let (p, spec) = spec.split_once(':').unwrap();
            let mut e = Self::new(spec, n);
            assert!(e.observer.is_some() && e.search.is_some() && n == 4);
            e.adjust = p.parse::<f64>().unwrap() / 100.;
            return e;
        }
        if let Some(spec) = name.strip_prefix("hold:") {
            let mut e = Self::new(spec, n);
            assert!(e.adjust > 0. && n == 4);
            e.preserve_dragon = true;
            return e;
        }
        if let Some(spec) = name.strip_prefix("owl:") {
            let mut e = Self::new(spec, n);
            e.search
                .as_mut()
                .expect("turn search required")
                .follow_reveal = true;
            return e;
        }
        if let Some(spec) = name.strip_prefix("route-") {
            let (p, spec) = spec.split_once(':').unwrap();
            let mut e = Self::new(spec, n);
            assert!(e.observer.is_some() && e.search.is_some() && n == 4);
            e.route = p.parse::<f32>().unwrap() / 100.;
            return e;
        }
        if let Some(spec) = name.strip_prefix("tree-") {
            let mut e = Self::new(&format!("field-{spec}"), n);
            e.split_field = true;
            return e;
        }
        if let Some(spec) = name.strip_prefix("field-") {
            let (p, spec) = spec.split_once(':').unwrap();
            let mut e = Self::new(spec, n);
            assert!(e.observer.is_some() && e.search.is_some() && n == 4);
            e.route = p.parse::<f32>().unwrap() / 100.;
            e.adaptive = true;
            return e;
        }
        if let Some(spec) = name
            .strip_prefix("veil-")
            .or_else(|| name.strip_prefix("likely-"))
            .or_else(|| name.strip_prefix("likelystakes-"))
            .or_else(|| name.strip_prefix("expectedstakes-"))
            .or_else(|| name.strip_prefix("recognized-"))
            .or_else(|| name.strip_prefix("marginal-"))
            .or_else(|| name.strip_prefix("decision-"))
            .or_else(|| name.strip_prefix("stakesveil-"))
            .or_else(|| name.strip_prefix("neighbor-"))
            .or_else(|| name.strip_prefix("conceal-"))
        {
            use magician_ai::insight::disguise::Audience;
            let (p, spec) = spec.split_once(':').unwrap();
            let mut e = Self::new(spec, n);
            assert!(e.observer.is_some() && e.search.is_some() && n == 4);
            e.conceal = p.parse::<f64>().unwrap() / 10000.;
            e.audience = if name.starts_with("veil-") {
                Some(Audience::Readers)
            } else if name.starts_with("likely-") {
                Some(Audience::LikelyReaders)
            } else if name.starts_with("likelystakes-") {
                Some(Audience::LikelyByStakes)
            } else if name.starts_with("expectedstakes-") {
                Some(Audience::ExpectedByStakes)
            } else if name.starts_with("recognized-") {
                Some(Audience::Recognized)
            } else if name.starts_with("marginal-") {
                Some(Audience::Marginal)
            } else if name.starts_with("decision-") {
                Some(Audience::Decision)
            } else if name.starts_with("stakesveil-") {
                Some(Audience::ByStakes)
            } else if name.starts_with("neighbor-") {
                Some(Audience::NextReader)
            } else {
                None
            };
            return e;
        }
        if let Some(spec) = name.strip_prefix("vary-") {
            let (p, spec) = spec.split_once(':').unwrap();
            let mut e = Self::new(spec, n);
            assert!(e.search.is_some());
            e.vary = p.parse::<f64>().unwrap() / 1000.;
            return e;
        }
        if let Some(spec) = name.strip_prefix("feint:") {
            let mut e = Self::new(spec, n);
            assert!(e.search.is_some() && e.observer.is_some() && n == 4);
            e.learned_feint = true;
            return e;
        }
        if let Some(spec) = name.strip_prefix("signal:") {
            let mut e = Self::new(spec, n);
            e.tells = true;
            return e;
        }
        if let Some(spec) = name.strip_prefix("recall:") {
            let mut e = Self::new(spec, n);
            e.observer
                .as_mut()
                .expect("recall requires an observer")
                .recall = true;
            return e;
        }
        for (prefix, model) in [
            ("multi:", Continuation::Multi),
            ("multi-old:", Continuation::EarlierMulti),
            ("aware:", Continuation::Aware),
            ("reply:", Continuation::Reply),
            ("reach:", Continuation::Reach),
            ("split:", Continuation::Split),
            ("reach-old:", Continuation::EarlierReach),
            ("aware-old:", Continuation::EarlierAware),
            ("wide:", Continuation::Wide),
            ("new:", Continuation::Second),
            ("four:", Continuation::Four(1)),
            ("four-b:", Continuation::Four(2)),
            ("four-c:", Continuation::Four(3)),
        ] {
            if let Some(spec) = name.strip_prefix(prefix) {
                if matches!(
                    model,
                    Continuation::Four(_)
                        | Continuation::Aware
                        | Continuation::EarlierAware
                        | Continuation::Reply
                        | Continuation::Reach
                        | Continuation::Split
                        | Continuation::EarlierReach
                ) {
                    assert_eq!(n, 4);
                }
                let mut e = Self::new(spec, n);
                e.continuation = model;
                return e;
            }
        }
        if let Some(spec) = name.strip_prefix("candidate:") {
            let mut e = Self::new(spec, n);
            e.candidate = true;
            return e;
        }
        if let Some(spec) = name.strip_prefix("v2:") {
            let (variant, params) = spec.split_once(':').unwrap_or((spec, ""));
            let mut e = if params.is_empty() {
                Self::new("turn:mid", n)
            } else {
                Self::new(&format!("turn:mid:{params}"), n)
            };
            let opts = observer::Options::default();
            e.observer = Some(match variant {
                "mix" => opts,
                "guard" => observer::Options {
                    bluff: 0.25,
                    ..opts
                },
                "guard-light" => observer::Options {
                    bluff: 0.12,
                    ..opts
                },
                "guard-aware" => observer::Options {
                    bluff: 0.04,
                    contextual: true,
                    ..opts
                },
                "guard-broad" => observer::Options {
                    bluff: 0.08,
                    contextual: true,
                    ..opts
                },
                "guard-low" => observer::Options {
                    bluff: 0.06,
                    ..opts
                },
                "guard-max" => observer::Options {
                    bluff: 0.55,
                    ..opts
                },
                "guard-strong" => observer::Options {
                    power: 1.,
                    noise: 0.01,
                    bluff: 0.25,
                    prior: [0.38, 0.12, 0.04, 0.04, 0.02, 0.08, 0.26, 0.06],
                    ..opts
                },
                "guard-tight" => observer::Options {
                    power: 1.,
                    noise: 0.004,
                    forget: 0.003,
                    bluff: 0.25,
                    ..opts
                },
                "basic" => observer::Options {
                    joint: false,
                    ..opts
                },
                "robust" => observer::Options {
                    power: 0.75,
                    noise: 0.09,
                    forget: 0.025,
                    ..opts
                },
                "tight" => observer::Options {
                    power: 1.0,
                    noise: 0.004,
                    forget: 0.003,
                    ..opts
                },
                "low" => observer::Options {
                    power: 0.5,
                    noise: 0.12,
                    forget: 0.02,
                    ..opts
                },
                "strong" => observer::Options {
                    power: 1.,
                    noise: 0.01,
                    prior: [0.38, 0.12, 0.04, 0.04, 0.02, 0.08, 0.26, 0.06],
                    ..opts
                },
                "cautious" => observer::Options {
                    power: 0.95,
                    noise: 0.012,
                    prior: [0.12, 0.1, 0.06, 0.1, 0.05, 0.12, 0.32, 0.13],
                    ..opts
                },
                _ => panic!("Unknown model {variant}"),
            });
            e.read = None;
            return e;
        }
        if let Some(spec) = name.strip_prefix("turn:") {
            let parts: Vec<_> = spec.split(':').collect();
            let mut e = Self::new(&format!("read-{}", parts[0]), n);
            let mut limits = turn::Limits::default();
            if parts.len() > 1 {
                limits.depth = parts[1].parse().unwrap();
            }
            if parts.len() > 2 {
                limits.threshold = parts[2].parse::<f64>().unwrap() / 1000.;
            }
            if parts.len() > 3 {
                limits.reveal = parts[3].parse::<f64>().unwrap() / 1000.;
            }
            if parts.len() > 4 {
                limits.cutoff = parts[4].parse::<f64>().unwrap() / 1000.;
            }
            e.search = Some(limits);
            e.model = None;
            return e;
        }
        match name {
            // Out-of-training preferences for independent robustness checks.
            "risk-taker" | "owl-hunter" | "conservative" => {
                out.preferences = Some(match name {
                    "risk-taker" => policy::Weights {
                        damage: 1.45,
                        healing: 0.7,
                        risk: 0.35,
                        clear: 1.3,
                        continuation: 0.95,
                        behavior: 0.45,
                        ..Default::default()
                    },
                    "owl-hunter" => policy::Weights {
                        secret: 2.8,
                        damage: 0.65,
                        healing: 1.25,
                        risk: 0.75,
                        behavior: 0.8,
                        ..Default::default()
                    },
                    _ => policy::Weights {
                        damage: 0.85,
                        healing: 1.35,
                        risk: 1.55,
                        continuation: 0.5,
                        behavior: 0.25,
                        ..Default::default()
                    },
                });
                return out;
            }
            "r3" => {
                out.model = neural::promoted_network(n);
                return out;
            }
            s if s.starts_with("nn:") => {
                out.model = Some(Network::load(&s[3..]).unwrap());
                return out;
            }
            s if s.starts_with("read-") => {
                let tag = s.split('-').nth(1).unwrap();
                let opts = match tag {
                    "mix" => Options::default(),
                    "low" => Options {
                        power: 0.6,
                        noise: 0.15,
                        ..Default::default()
                    },
                    "mid" => Options {
                        power: 0.95,
                        noise: 0.022,
                        ..Default::default()
                    },
                    "fit" => Options {
                        power: 1.,
                        noise: 0.005,
                        adaptation: 1.,
                        ..Default::default()
                    },
                    "strong" => Options {
                        power: 1.,
                        noise: 0.01,
                        prior: [0.6, 0.18, 0.08, 0.1, 0.04],
                        ..Default::default()
                    },
                    "fixed" => Options {
                        power: 1.,
                        noise: 0.012,
                        prior: [1., 0., 0., 0., 0.],
                        ..Default::default()
                    },
                    _ => panic!("unknown reader {s}"),
                };
                out.read = Some(opts);
                if !s.ends_with("-plan") {
                    out.model = neural::promoted_network(n);
                }
                return out;
            }
            _ => {
                if let Some(num) = name.strip_prefix("retry-") {
                    out.version = Version::Tactician;
                    out.budget = 1;
                    out.retry = Some(num.parse().unwrap());
                } else {
                    out.version = Version::try_from(name.to_owned()).unwrap().for_players(n);
                    out.budget = out.version.default_budget();
                }
            }
        }
        out
    }

    pub fn spawn(&self, seed: u64) -> Bot<'_> {
        let mut agent = Agent::new(self.version, seed, self.budget);
        if let Some(w) = &self.preferences {
            agent.weights = w.clone();
        }
        if self.read.is_some() || self.observer.is_some() {
            agent.weights.behavior = 0.;
        }
        Bot {
            closing: self.closing.as_ref().map(|e| Box::new(e.spawn(seed))),
            cfg: self,
            agent,
            observer: Default::default(),
            memory: Memory::default(),
            last: None,
            random: seed | 1,
            forecast: None,
            concealed: None,
        }
    }
}

#[derive(Clone)]
pub struct Bot<'a> {
    // For tests against changing opponents. Both policies see only this
    // seat's observations; no memories or private information change seats.
    closing: Option<Box<Bot<'a>>>,
    pub cfg: &'a Entry,
    pub agent: Agent,
    pub memory: Memory,
    pub observer: observer::Memory,
    pub last: Option<u8>,
    random: u64,
    pub forecast: Option<magician_ai::insight::signal::Forecast>,
    /// Only available for the embedded expert's ordinary decisions with
    /// multiple finite estimates. The special dragon comparison is excluded.
    pub concealed: Option<bool>,
}

impl Bot<'_> {
    pub fn decision_belief(&self, o: &Observation) -> Option<magician_ai::belief::Belief> {
        let b = self.agent.belief.as_ref().unwrap();
        if self.cfg.adjust > 0. {
            let mut posterior =
                calibration::adjust(o, b, &self.observer, calibrator(), self.cfg.adjust);
            if self.cfg.preserve_dragon {
                calibration::preserve_dragon(&self.observer, b, &mut posterior);
            }
            Some(posterior)
        } else {
            None
        }
    }
    pub fn observe(&mut self, o: &Observation) {
        self.observe_control(o, false);
    }

    // Offline paired experiment: apply the same physical observation with
    // the declarer's soft likelihood turned off for exactly one update.
    pub fn observe_control(&mut self, o: &Observation, neutral: bool) {
        if let Some(later) = &mut self.closing {
            later.observe_control(o, neutral);
        }
        if let Some(mut opt) = self.cfg.observer {
            opt.timeline = self.cfg.adjust > 0. && calibrator().needs_timeline();
            if neutral {
                opt.power = 0.;
                opt.forget = 0.;
                opt.bluff = 0.;
            }
            if let Some(b) = &mut self.agent.belief {
                let reader = self.cfg.reader(false);
                self.observer.observe(b, o, reader, opt).unwrap();
            } else {
                self.observer.init(o);
            }
        }
        if let Some(opt) = &self.cfg.read {
            if let Some(b) = &mut self.agent.belief {
                self.memory.observe(b, o, reader(), opt);
            } else {
                self.memory.init(o);
            }
        }
        if self.cfg.retry.is_some() {
            if self
                .agent
                .belief
                .as_ref()
                .is_none_or(|b| b.round != o.round)
            {
                self.last = None;
            }
            if let Some(t) = &o.last_transition
                && t.player == o.viewer.unwrap()
                && t.sequence == o.sequence
                && let Action::Cast { spell } = t.action
            {
                self.last = if t.success == Some(false) {
                    Some(spell)
                } else {
                    None
                };
            }
        }
        let behavior = self.agent.weights.behavior;
        if neutral {
            self.agent.weights.behavior = 0.;
        }
        self.agent.observe(o).unwrap();
        self.agent.weights.behavior = behavior;
    }

    pub fn plan(
        &self,
        o: &Observation,
        b: &magician_ai::belief::Belief,
        limits: turn::Limits,
    ) -> turn::Result {
        let history = if self.cfg.observer.is_some() {
            &self.observer.history
        } else {
            &self.memory.history
        };
        let start = if self.cfg.stakes { stakes() } else { equity() };
        let value = self.cfg.continuation.value();
        // Simulated opponents in the optional feint search keep their
        // neutral tables. A conditional table is local to this viewer.
        if self.cfg.route == 0. {
            turn::plan(o, b, history, start, value, limits)
        } else {
            let mix = population::Readings::from_memory(b, &self.observer);
            if mix.mean() >= self.cfg.route.abs() {
                turn::plan(o, b, history, start, value, limits)
            } else if self.cfg.route < 0. {
                turn::plan(o, b, history, start, four_value(3), limits)
            } else {
                let table = start.with_readings(profiles(), mix);
                let estimator: &dyn Evaluator = if self.cfg.split_field {
                    use magician_ai::insight::reach::Mixed;
                    static MODEL: OnceLock<Mixed> = OnceLock::new();
                    MODEL.get_or_init(|| {
                        let path = std::env::var("TM_MIXED").expect("set TM_MIXED");
                        Mixed::load(&std::fs::read(path).unwrap()).unwrap()
                    })
                } else if self.cfg.adaptive {
                    adaptive_value()
                } else {
                    population_value()
                };
                turn::plan(o, b, history, &table, estimator, limits)
            }
        }
    }

    #[allow(dead_code)] // Used by the one-HP counterfactual study.
    pub fn backfire(
        &self,
        o: &Observation,
        b: &magician_ai::belief::Belief,
    ) -> Option<(usize, f64)> {
        let start = if self.cfg.stakes { stakes() } else { equity() };
        if self.cfg.route > 0. {
            let mix = population::Readings::from_memory(b, &self.observer);
            if mix.mean() < self.cfg.route {
                return turn::backfire(o, b, &start.with_readings(profiles(), mix));
            }
        }
        turn::backfire(o, b, start)
    }

    pub fn act(&mut self, o: &Observation) -> Action {
        self.concealed = None;
        if let Some(later) = &mut self.closing
            && o.players.iter().any(|p| p.score >= 4)
        {
            return later.act(o);
        }
        // An aggressive stress-test opponent. This player always tries the
        // feint in a critical finish, whatever else they might accomplish.
        if self.cfg.bait
            && o.phase == Phase::Playing
            && o.minimum == 1
            && o.players[o.turn].hp > 3
            && !o.legal_actions.contains(&Action::Stop)
        {
            let next = (o.turn + 1) % 4;
            let b = &o.players[next];
            if b.score + b.secret_count as u32 >= 5
                && b.hand.as_ref().unwrap().contains(&1)
                && o.players
                    .iter()
                    .enumerate()
                    .any(|(i, p)| i != next && p.hp <= 3)
            {
                return Action::Cast { spell: 1 };
            }
        }
        if let Some(limits) = self.cfg.search.filter(|_| o.phase == Phase::Playing) {
            let belief = self.decision_belief(o);
            let b = belief
                .as_ref()
                .unwrap_or_else(|| self.agent.belief.as_ref().unwrap());
            let mut d = self.plan(o, b, limits);
            if self.cfg.conceal > 0. {
                let model = self.cfg.reader(true);
                use magician_ai::insight::disguise;
                if let Some(audience) = self.cfg.audience {
                    disguise::table(
                        o,
                        b,
                        &self.observer,
                        model,
                        &mut d,
                        self.cfg.conceal,
                        audience,
                    );
                } else {
                    disguise::refine(o, b, &self.observer, model, &mut d, self.cfg.conceal);
                }
            }
            if self.cfg.vary > 0. && d.values[d.choice] < 0.99 {
                // Randomize only between near-indifferent legal actions.
                let mut best = f64::NEG_INFINITY;
                for (a, &v) in d.values.iter().enumerate() {
                    if !v.is_finite() {
                        continue;
                    }
                    self.random ^= self.random << 13;
                    self.random ^= self.random >> 7;
                    self.random ^= self.random << 17;
                    let score =
                        v + self.cfg.vary * (self.random >> 11) as f64 / (1u64 << 53) as f64;
                    if score > best {
                        best = score;
                        d.choice = a;
                    }
                }
            }
            if self.cfg.tells {
                use magician_ai::insight::signal;
                let observer = self.cfg.reader(true);
                let models = signal::Models {
                    observer,
                    table: equity(),
                    value: self.cfg.continuation.value(),
                };
                self.forecast = if self.cfg.learned_feint {
                    let estimate =
                        feint::assess(o, b, &self.observer, equity(), &d, feint_models());
                    if let Some(f) = estimate {
                        signal::consider(&mut d, f);
                    }
                    estimate
                } else {
                    signal::refine(o, b, &self.observer, &models, &mut d)
                };
            }
            return magician_ai::features::action(d.choice).unwrap();
        }
        // Calibration anchors differing from easy only by their HP threshold.
        if let Some(hp) = self.cfg.retry.filter(|_| o.phase == Phase::Playing) {
            if o.legal_actions.contains(&Action::Stop) {
                return Action::Stop;
            }
            let mut p = policy::prior(o);
            if o.players[o.turn].hp <= hp
                && let Some(s) = self.last
            {
                p[s as usize] = -1.;
            }
            let spell = (1..=8).max_by(|&i, &j| p[i].total_cmp(&p[j])).unwrap() as u8;
            return Action::Cast { spell };
        }
        if let Some(net) = &self.cfg.model {
            neural::decide(&mut self.agent, net, o).unwrap().action
        } else {
            let d = self.agent.decide(o).unwrap();
            if self.agent.version == Version::Expert4
                && o.phase == Phase::Playing
                && d.estimates.len() >= 2
                && !(d.action == Action::Cast { spell: 1 } && d.probabilities[1] == 0.)
            {
                // Reproduce the planner's tie-break (highest ID), regardless
                // of where Stop appears in the API's list of legal actions.
                let top = d
                    .estimates
                    .iter()
                    .max_by(|a, b| {
                        a.value.total_cmp(&b.value).then_with(|| {
                            policy::action_id(&a.action).cmp(&policy::action_id(&b.action))
                        })
                    })
                    .unwrap();
                self.concealed = Some(d.action != top.action);
            }
            d.action
        }
    }
}

//! Persist concrete IDs so balance updates apply only to new games.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "String", into = "String")]
pub enum Version {
    Apprentice,
    Apprentice2,
    Tactician,
    Rollout,
    Ismcts,
    BeliefSearch,
    Planner,
    Champion,
    Behavior,
    Strategist,
    Champion3,
    Memory(u8),
    Blend(u8),
    /// Fractional percentage points for calibrating the normal difficulty.
    BlendTenths(u16),
    Careful(u8),
    Planning(u8),
    /// Original per-player-count residual experts, frozen as a single bundle.
    PreviousExpert,
    Expert4,
    /// Only resolved after the first participant observation arrives.
    Normal,
}

impl Version {
    pub fn id(self) -> String {
        match self {
            Self::Apprentice => "apprentice-v1",
            Self::Apprentice2 => "apprentice-v2",
            Self::Tactician => "tactician-v1",
            Self::Rollout => "rollout-v1",
            Self::Ismcts => "ismcts-v1",
            Self::BeliefSearch => "belief-search-v1",
            Self::Planner => "planner-v1",
            Self::Champion => "planner-v2",
            Self::Behavior => "behavior-v1",
            Self::Strategist => "strategist-v1",
            Self::Champion3 => "planner-v3",
            Self::Expert4 => "expectimax-v4",
            Self::Memory(x) => return format!("memory-{x}"),
            Self::Blend(x) => return format!("blend-{x}"),
            Self::BlendTenths(x) => return format!("blend-{}.{}", x / 10, x % 10),
            Self::Careful(x) => return format!("careful-{x}"),
            Self::Planning(x) => return format!("planning-{x}"),
            Self::Normal => "normal",
            Self::PreviousExpert => "r3",
        }
        .into()
    }

    pub fn for_players(self, n: usize) -> Self {
        assert!((2..=5).contains(&n));
        match self {
            // Frozen at the Easy / previous-expert midpoint in models/round4/levels.json.
            Self::Normal => [
                Self::Careful(23),
                Self::BlendTenths(52),
                Self::BlendTenths(59),
                Self::Blend(12),
            ][n - 2],
            _ => self,
        }
    }
    pub fn default_budget(self) -> u32 {
        match self {
            Self::Normal => 0, // resolve with the player count
            Self::Rollout => 48,
            Self::Ismcts => 768,
            Self::BeliefSearch => 128,
            Self::Planner | Self::Planning(0..=50) => 2,
            Self::Planning(_) => 5,
            Self::Champion
            | Self::Behavior
            | Self::Strategist
            | Self::Champion3
            | Self::PreviousExpert
            | Self::Expert4 => 5,
            _ => 1,
        }
    }
    pub fn difficulty(d: &str) -> Self {
        match d {
            "easy" => Self::Apprentice2,
            "hard" => Self::PreviousExpert,
            "expert" => Self::Expert4,
            _ => Self::Normal,
        }
    }
}

impl From<Version> for String {
    fn from(v: Version) -> Self {
        v.id()
    }
}

impl TryFrom<String> for Version {
    type Error = String;
    fn try_from(name: String) -> Result<Self, String> {
        let percent = |s: &str| {
            s.parse::<u8>()
                .ok()
                .filter(|&p| p <= 100)
                .ok_or_else(|| format!("Invalid policy setting: {name}"))
        };
        match name.as_str() {
            s @ ("easy" | "normal" | "hard" | "expert") => Ok(Self::difficulty(s)),
            "apprentice-v1" => Ok(Self::Apprentice),
            "apprentice-v2" => Ok(Self::Apprentice2),
            "tactician-v1" => Ok(Self::Tactician),
            "rollout-v1" => Ok(Self::Rollout),
            "ismcts-v1" => Ok(Self::Ismcts),
            "belief-search-v1" => Ok(Self::BeliefSearch),
            "planner-v1" => Ok(Self::Planner),
            "planner-v2" => Ok(Self::Champion),
            "behavior-v1" => Ok(Self::Behavior),
            "strategist-v1" => Ok(Self::Strategist),
            "planner-v3" => Ok(Self::Champion3),
            "r3" => Ok(Self::PreviousExpert),
            "expectimax-v4" => Ok(Self::Expert4),
            s if s.starts_with("memory-") => Ok(Self::Memory(percent(&s[7..])?)),
            s if s.starts_with("blend-") => {
                if let Some((whole, digit)) = s[6..].split_once('.') {
                    let value = percent(whole)?;
                    if value == 100
                        || digit.len() != 1
                        || !matches!(digit.as_bytes()[0], b'1'..=b'9')
                    {
                        return Err(format!("Invalid fractional blend: {name}"));
                    }
                    return Ok(Self::BlendTenths(
                        u16::from(value) * 10 + u16::from(digit.as_bytes()[0] - b'0'),
                    ));
                }
                Ok(Self::Blend(percent(&s[6..])?))
            }
            s if s.starts_with("careful-") => Ok(Self::Careful(percent(&s[8..])?)),
            s if s.starts_with("planning-") => Ok(Self::Planning(percent(&s[9..])?)),
            _ => Err(format!("Unknown version {name}")),
        }
    }
}

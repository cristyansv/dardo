//! What the user chose about what is shown.

use serde::{Deserialize, Serialize};

/// How fast the companion glides to what the agent points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl Speed {
    pub(crate) fn factor(self) -> f64 {
        match self {
            Speed::Slow => 0.65,
            Speed::Normal => 1.0,
            Speed::Fast => 1.6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choices {
    /// The companion shows. Without it, it still comes out to ask something.
    pub companion: bool,
    /// It stays beside the pointer. If not, it stays where it last was.
    pub follows_pointer: bool,
    pub speed: Speed,
    /// The pictures that the model gets have the drawings.
    pub drawings_seen: bool,
    /// They have the companion too.
    pub companion_seen: bool,
}

impl Default for Choices {
    fn default() -> Choices {
        Choices {
            companion: true,
            follows_pointer: true,
            speed: Speed::Normal,
            drawings_seen: true,
            companion_seen: false,
        }
    }
}

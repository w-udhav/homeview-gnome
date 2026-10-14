//! The four ways of being at the computer. A mode is something you pick (or
//! leave on "auto"); it biases which tile gets the big slot, nothing more.

use crate::mood::Category;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Listen,
    Build,
    Think,
    Play,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Listen => "listen",
            Mode::Build => "build",
            Mode::Think => "think",
            Mode::Play => "play",
        }
    }

    /// "auto" (or anything unknown) means no manual mode.
    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_lowercase().as_str() {
            "listen" => Some(Mode::Listen),
            "build" => Some(Mode::Build),
            "think" => Some(Mode::Think),
            "play" => Some(Mode::Play),
            _ => None,
        }
    }
}

/// A gentle nudge, never an automatic switch: what mode would fit what you are
/// doing, if it differs from the one you picked.
pub fn suggest(current: Option<Mode>, category: Category, idle: bool, playing_music: bool) -> Option<Mode> {
    // On auto the layout already follows context; nothing to suggest.
    let cur = current?;
    let want = if idle {
        None
    } else if category == Category::Play {
        Some(Mode::Play)
    } else if category == Category::Work {
        Some(Mode::Build)
    } else if playing_music {
        Some(Mode::Listen)
    } else {
        None
    };
    want.filter(|m| *m != cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_roundtrips() {
        for m in [Mode::Listen, Mode::Build, Mode::Think, Mode::Play] {
            assert_eq!(Mode::parse(m.as_str()), Some(m));
        }
        assert_eq!(Mode::parse("auto"), None);
        assert_eq!(Mode::parse("  BUILD "), Some(Mode::Build));
    }

    #[test]
    fn suggestions_are_gentle() {
        // Auto never suggests.
        assert_eq!(suggest(None, Category::Work, false, false), None);
        // Listening while coding suggests Build.
        assert_eq!(suggest(Some(Mode::Listen), Category::Work, false, true), Some(Mode::Build));
        // Already in the right mode: nothing.
        assert_eq!(suggest(Some(Mode::Build), Category::Work, false, false), None);
        // A game suggests Play; idle suggests nothing.
        assert_eq!(suggest(Some(Mode::Think), Category::Play, false, false), Some(Mode::Play));
        assert_eq!(suggest(Some(Mode::Think), Category::Play, true, false), None);
        // Music with nothing else going on suggests Listen.
        assert_eq!(suggest(Some(Mode::Build), Category::Other, false, true), Some(Mode::Listen));
    }
}

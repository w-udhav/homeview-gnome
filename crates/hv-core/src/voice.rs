//! The companion's voice: a few warm words at the right moments. It is quiet
//! by design: a minimum gap between lines, never the same line twice in a row,
//! and nothing that scolds.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    BackFromIdle,
    AiDone,
    TimerDone,
    FocusBlock,
    Commit,
    NoteSaved,
    FirstSong,
    LateNight,
}

fn lines(c: Cue) -> &'static [&'static str] {
    match c {
        Cue::BackFromIdle => &["Welcome back.", "There you are."],
        Cue::AiDone => &["That’s finished.", "Nice, it’s done."],
        Cue::TimerDone => &["Time’s up. Nice work.", "That’s the timer. Well done."],
        Cue::FocusBlock => &["That was a solid block.", "Good stretch of focus."],
        Cue::Commit => &["Another commit. Steady.", "Saved to history."],
        Cue::NoteSaved => &["Kept it safe.", "Got it."],
        Cue::FirstSong => &["Good pick.", "Oh, I like this one."],
        Cue::LateNight => &["Still going? I’m here.", "It’s late. No rush."],
    }
}

/// Cues that may interrupt the quiet period (something just finished).
fn urgent(c: Cue) -> bool {
    matches!(c, Cue::TimerDone | Cue::AiDone | Cue::NoteSaved)
}

const MIN_GAP: f64 = 90.0;
const URGENT_GAP: f64 = 8.0;
const SHOW_FOR: f64 = 8.0;

#[derive(Debug, Default)]
pub struct Voice {
    last_at: Option<f64>,
    last_text: Option<&'static str>,
    turn: usize,
}

impl Voice {
    /// The line to show (and until when), or None if it should stay quiet.
    pub fn say(&mut self, cue: Cue, now: f64) -> Option<(String, f64)> {
        if let Some(at) = self.last_at {
            let gap = if urgent(cue) { URGENT_GAP } else { MIN_GAP };
            if now - at < gap {
                return None;
            }
        }
        let options = lines(cue);
        self.turn += 1;
        let mut pick = options[self.turn % options.len()];
        if Some(pick) == self.last_text {
            pick = options[(self.turn + 1) % options.len()];
            if Some(pick) == self.last_text {
                return None;
            }
        }
        self.last_at = Some(now);
        self.last_text = Some(pick);
        Some((pick.to_string(), now + SHOW_FOR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_quiet_between_lines() {
        let mut v = Voice::default();
        assert!(v.say(Cue::BackFromIdle, 0.0).is_some());
        assert!(v.say(Cue::Commit, 30.0).is_none());
        assert!(v.say(Cue::Commit, 100.0).is_some());
    }

    #[test]
    fn something_finishing_may_speak_sooner() {
        let mut v = Voice::default();
        assert!(v.say(Cue::BackFromIdle, 0.0).is_some());
        assert!(v.say(Cue::AiDone, 10.0).is_some());
        assert!(v.say(Cue::FirstSong, 12.0).is_none());
    }

    #[test]
    fn never_repeats_the_same_line_back_to_back() {
        let mut v = Voice::default();
        let mut prev: Option<String> = None;
        for i in 0..10 {
            if let Some((t, until)) = v.say(Cue::NoteSaved, i as f64 * 20.0) {
                assert_ne!(Some(t.clone()), prev);
                assert!(until > i as f64 * 20.0);
                prev = Some(t);
            }
        }
        assert!(prev.is_some());
    }

    #[test]
    fn no_line_is_a_scolding() {
        for c in [Cue::BackFromIdle, Cue::AiDone, Cue::TimerDone, Cue::FocusBlock, Cue::Commit, Cue::NoteSaved, Cue::FirstSong, Cue::LateNight] {
            for l in lines(c) {
                let low = l.to_lowercase();
                assert!(!low.contains("stop") && !low.contains("should") && !low.contains("focus!") && !low.contains("distract"), "{l}");
            }
        }
    }
}

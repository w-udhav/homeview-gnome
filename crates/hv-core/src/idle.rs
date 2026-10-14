//! What the face does when you are not doing anything: it reads, surfs the
//! web, or dozes off, and wakes with a yawn and slowly opening eyes. A tiny
//! state machine driven by the animation loop; `pose()` consults it only when
//! nothing else (work, music, an AI task, real idleness) claims the face.

const FIRST_DELAY: (f32, f32) = (20.0, 40.0);
const BETWEEN: (f32, f32) = (30.0, 70.0);
const BROWSE_FOR: (f32, f32) = (12.0, 24.0);
const READ_FOR: (f32, f32) = (14.0, 28.0);
const SLEEP_FOR: (f32, f32) = (20.0, 45.0);
const DROWSE_FOR: f64 = 3.5;
const YAWN_FOR: f64 = 2.6;
const WAKE_FOR: f64 = 3.2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Read,
    Browse,
    /// Eyes drooping, head nodding, not yet asleep.
    Drowse,
    Sleep,
    Yawn,
    /// Eyes opening slowly.
    Wake,
}

impl Act {
    pub fn pose(self) -> &'static str {
        match self {
            Act::Read => "read",
            Act::Browse => "browse",
            Act::Drowse => "doze",
            Act::Sleep => "sleep",
            Act::Yawn => "yawn",
            Act::Wake => "wake",
        }
    }

    /// Short acts that finish even if the user does something else.
    fn is_waking(self) -> bool {
        matches!(self, Act::Yawn | Act::Wake)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Idler {
    act: Option<(Act, f64, f64)>, // act, start, end
    next_at: f64,
    was_free: bool,
}

fn span(r: f32, (lo, hi): (f32, f32)) -> f64 {
    (lo + (hi - lo) * r) as f64
}

impl Idler {
    /// The act in progress, if any.
    pub fn act(&self) -> Option<Act> {
        self.act.map(|a| a.0)
    }

    /// Progress through the current act, 0..1.
    pub fn progress(&self, now: f64) -> f32 {
        match self.act {
            Some((_, s, e)) if e > s => (((now - s) / (e - s)) as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    /// The yawn/wake phase, which plays even when the user returns.
    pub fn waking_pose(&self) -> Option<&'static str> {
        self.act.filter(|a| a.0.is_waking()).map(|a| a.0.pose())
    }

    /// The pose for the face when nothing else claims it.
    pub fn pose(&self) -> Option<&'static str> {
        self.act.map(|a| a.0.pose())
    }

    /// Start waking up now (the user is back from a long break).
    pub fn begin_waking(&mut self, now: f64) {
        self.act = Some((Act::Yawn, now, now + YAWN_FOR));
        self.next_at = now + YAWN_FOR + WAKE_FOR + span(0.5, BETWEEN);
    }

    /// Advance the state machine. `free` is true when nothing claims the face.
    /// `rand` yields numbers in 0..1. Returns true when a doze was cut short
    /// (so the face can jump awake).
    pub fn tick(&mut self, free: bool, now: f64, rand: &mut dyn FnMut() -> f32) -> bool {
        let mut startled = false;
        if let Some((act, _, end)) = self.act {
            if !free && !act.is_waking() {
                startled = matches!(act, Act::Sleep | Act::Drowse);
                self.act = None;
                self.next_at = now + span(rand(), FIRST_DELAY);
            } else if now >= end {
                self.act = match act {
                    Act::Drowse => Some((Act::Sleep, now, now + span(rand(), SLEEP_FOR))),
                    Act::Sleep => Some((Act::Yawn, now, now + YAWN_FOR)),
                    Act::Yawn => Some((Act::Wake, now, now + WAKE_FOR)),
                    Act::Read | Act::Browse | Act::Wake => None,
                };
                if self.act.is_none() {
                    self.next_at = now + span(rand(), BETWEEN);
                }
            }
        }
        if !free {
            self.was_free = false;
            return startled;
        }
        if !self.was_free {
            // Just became free: wait a while before getting up to anything.
            self.was_free = true;
            if self.act.is_none() {
                self.next_at = now + span(rand(), FIRST_DELAY);
            }
        }
        if self.act.is_none() && now >= self.next_at {
            let r = rand();
            self.act = Some(if r < 0.32 {
                (Act::Read, now, now + span(rand(), READ_FOR))
            } else if r < 0.64 {
                (Act::Browse, now, now + span(rand(), BROWSE_FOR))
            } else {
                (Act::Drowse, now, now + DROWSE_FOR)
            });
        }
        startled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(idler: &mut Idler, free: bool, from: f64, to: f64, r: f32) -> Vec<&'static str> {
        let mut seen = Vec::new();
        let mut t = from;
        while t < to {
            idler.tick(free, t, &mut || r);
            if let Some(p) = idler.pose() {
                if seen.last() != Some(&p) {
                    seen.push(p);
                }
            }
            t += 0.5;
        }
        seen
    }

    #[test]
    fn nothing_happens_right_away() {
        let mut i = Idler::default();
        assert!(run(&mut i, true, 0.0, 15.0, 0.5).is_empty());
    }

    #[test]
    fn dozes_then_yawns_then_wakes_slowly() {
        let mut i = Idler::default();
        // r = 0.9 always picks the drowse branch.
        let seen = run(&mut i, true, 0.0, 400.0, 0.9);
        let start = seen.iter().position(|p| *p == "doze").expect("never dozed");
        assert_eq!(&seen[start..start + 4], ["doze", "sleep", "yawn", "wake"]);
    }

    #[test]
    fn reads_and_browses() {
        let mut i = Idler::default();
        assert!(run(&mut i, true, 0.0, 100.0, 0.1).contains(&"read"));
        let mut i = Idler::default();
        assert!(run(&mut i, true, 0.0, 100.0, 0.4).contains(&"browse"));
    }

    #[test]
    fn work_cancels_and_a_doze_startles() {
        let mut i = Idler::default();
        run(&mut i, true, 0.0, 60.0, 0.9);
        assert!(matches!(i.act(), Some(Act::Drowse | Act::Sleep)));
        assert!(i.tick(false, 61.0, &mut || 0.5));
        assert!(i.act().is_none());
    }

    #[test]
    fn yawn_finishes_even_when_busy() {
        let mut i = Idler::default();
        i.begin_waking(10.0);
        assert_eq!(i.waking_pose(), Some("yawn"));
        i.tick(false, 11.0, &mut || 0.5);
        assert_eq!(i.waking_pose(), Some("yawn"));
        i.tick(false, 13.0, &mut || 0.5);
        assert_eq!(i.waking_pose(), Some("wake"));
        i.tick(false, 17.0, &mut || 0.5);
        assert!(i.act().is_none());
    }
}

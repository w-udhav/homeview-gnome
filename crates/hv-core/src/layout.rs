//! Which components to show, and in which bento slot.
//!
//! The grid is two columns wide. Slots:
//!   hero   2x2   the one thing that matters most right now
//!   tall   1x2   next most relevant
//!   square 1x1   two of these stack beside the tall tile
//!   wide   2x1   a last strip
//! plus a fixed toggles `strip` at the bottom.
//!
//! Relevance comes from live context. The UI only applies a new layout when the
//! popup opens, so tiles never jump under the pointer.

use crate::mode::Mode;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Hero,
    Tall,
    Square,
    Wide,
    Strip,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Placed {
    pub id: &'static str,
    pub slot: Slot,
}

#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub timer_active: bool,
    pub ai_busy: bool,
    pub tokens_today: bool,
    pub playing: bool,
    pub has_track: bool,
    pub working: bool,
    pub idle: bool,
    pub weather: bool,
    pub has_project: bool,
    pub notes_today: bool,
    pub mode: Option<Mode>,
    /// A game is the focused window right now.
    pub playing_game: bool,
    /// Any time spent in games today.
    pub play_today: bool,
}

/// Slots each component knows how to draw.
fn supports(id: &str, slot: Slot) -> bool {
    use Slot::*;
    match id {
        "now_playing" | "timer" | "assistant" | "project" => matches!(slot, Hero | Tall | Square | Wide),
        "day" => matches!(slot, Hero | Tall | Wide),
        "weather" => matches!(slot, Square | Wide),
        "play" => matches!(slot, Hero | Tall | Square | Wide),
        "notes" => matches!(slot, Hero | Tall | Square | Wide),
        _ => false,
    }
}

/// Picking a mode lifts the tiles that belong to it, by an amount large enough to
/// beat any context score. A running timer (400) still wins.
const BOOST: u32 = 150;

fn mode_boosts(m: Mode) -> &'static [(&'static str, u32)] {
    match m {
        Mode::Listen => &[("now_playing", BOOST)],
        Mode::Build => &[("project", BOOST), ("assistant", BOOST)],
        // Notes lead; the day summary supports.
        Mode::Think => &[("notes", BOOST + 60), ("day", BOOST)],
        Mode::Play => &[("play", BOOST), ("now_playing", BOOST)],
    }
}

/// (id, relevance). Higher is more relevant. Absent components are omitted.
pub fn scores(i: &Inputs) -> Vec<(&'static str, u32)> {
    let mut v = vec![
        ("timer", if i.timer_active { 400 } else { 22 }),
        ("assistant", if i.ai_busy { 85 } else if i.tokens_today { 35 } else { 20 }),
        ("day", if i.idle { 75 } else { 50 }),
    ];
    // Capturing a thought is always one tap away, so notes is always a candidate.
    v.push(("notes", if i.notes_today { 40 } else { 18 }));
    if i.has_project {
        v.push(("project", if i.working { 80 } else { 40 }));
    }
    if i.has_track {
        v.push(("now_playing", if i.playing { 90 } else { 45 }));
    }
    if i.weather {
        v.push(("weather", if i.working { 30 } else { 55 }));
    }
    if i.playing_game {
        v.push(("play", 80));
    } else if i.play_today {
        v.push(("play", 28));
    }
    if let Some(m) = i.mode {
        for (id, s) in v.iter_mut() {
            if let Some((_, extra)) = mode_boosts(m).iter().find(|(t, _)| t == id) {
                *s += extra;
            }
        }
    }
    v
}

pub fn rank(i: &Inputs) -> Vec<Placed> {
    let mut left = scores(i);
    // Stable: equal scores keep the declaration order above.
    left.sort_by(|a, b| b.1.cmp(&a.1));

    let mut out = Vec::new();
    for slot in [Slot::Hero, Slot::Tall, Slot::Square, Slot::Square, Slot::Wide] {
        if let Some(pos) = left.iter().position(|(id, _)| supports(id, slot)) {
            let (id, _) = left.remove(pos);
            out.push(Placed { id, slot });
        }
    }
    out.push(Placed { id: "toggles", slot: Slot::Strip });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(v: &[Placed]) -> Vec<(&'static str, Slot)> {
        v.iter().map(|p| (p.id, p.slot)).collect()
    }

    #[test]
    fn music_beats_working() {
        let l = rank(&Inputs { playing: true, has_track: true, working: true, ai_busy: true, has_project: true, ..Default::default() });
        assert_eq!(l[0], Placed { id: "now_playing", slot: Slot::Hero });
        assert_eq!(l[1].id, "assistant");
        assert_eq!(l[1].slot, Slot::Tall);
        assert_eq!(l[2].id, "project");
    }

    #[test]
    fn running_timer_is_hero() {
        let l = rank(&Inputs { timer_active: true, playing: true, has_track: true, ..Default::default() });
        assert_eq!(l[0], Placed { id: "timer", slot: Slot::Hero });
        assert_eq!(l[1].id, "now_playing");
    }

    #[test]
    fn working_without_music_leads_with_the_assistant_then_the_project() {
        let l = rank(&Inputs { working: true, ai_busy: true, has_project: true, ..Default::default() });
        assert_eq!(l[0].id, "assistant");
        assert_eq!(l[1].id, "project");
    }

    #[test]
    fn working_alone_leads_with_the_project() {
        let l = rank(&Inputs { working: true, has_project: true, ..Default::default() });
        assert_eq!(l[0], Placed { id: "project", slot: Slot::Hero });
    }

    #[test]
    fn idle_shows_the_day_and_weather() {
        let l = rank(&Inputs { idle: true, weather: true, ..Default::default() });
        assert_eq!(l[0], Placed { id: "day", slot: Slot::Hero });
        assert!(l.iter().any(|p| p.id == "weather"));
    }

    #[test]
    fn weather_never_takes_a_big_slot() {
        let l = rank(&Inputs { weather: true, ..Default::default() });
        for p in &l {
            if p.id == "weather" {
                assert!(matches!(p.slot, Slot::Square | Slot::Wide));
            }
        }
    }

    #[test]
    fn no_component_is_placed_twice_and_toggles_last() {
        let l = rank(&Inputs { playing: true, has_track: true, working: true, ai_busy: true, weather: true, timer_active: true, has_project: true, ..Default::default() });
        let mut ids: Vec<_> = l.iter().map(|p| p.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
        assert_eq!(l.last().unwrap().slot, Slot::Strip);
        assert_eq!(slots(&l)[0].1, Slot::Hero);
    }

    #[test]
    fn each_mode_leads_with_its_tile() {
        let base = Inputs { playing: true, has_track: true, working: true, ai_busy: true, play_today: true, has_project: true, ..Default::default() };
        let hero = |mode| rank(&Inputs { mode: Some(mode), ..base.clone() })[0].id;
        assert_eq!(hero(Mode::Listen), "now_playing");
        assert_eq!(hero(Mode::Think), "notes");
        assert!(["project", "assistant"].contains(&hero(Mode::Build)));
        assert!(["play", "now_playing"].contains(&hero(Mode::Play)));
    }

    #[test]
    fn a_running_timer_still_beats_a_mode() {
        let i = Inputs { timer_active: true, has_track: true, playing: true, mode: Some(Mode::Listen), ..Default::default() };
        assert_eq!(rank(&i)[0].id, "timer");
    }

    #[test]
    fn auto_mode_matches_context() {
        let i = Inputs { working: true, has_project: true, ..Default::default() };
        assert_eq!(rank(&i)[0].id, "project");
        assert_eq!(rank(&Inputs { mode: None, ..i }).first().map(|p| p.id), Some("project"));
    }

    #[test]
    fn every_placement_is_supported() {
        for bits in 0u32..512 {
            let i = Inputs {
                timer_active: bits & 1 != 0,
                ai_busy: bits & 2 != 0,
                tokens_today: bits & 4 != 0,
                playing: bits & 8 != 0,
                has_track: bits & 8 != 0 || bits & 16 != 0,
                working: bits & 32 != 0,
                idle: bits & 64 != 0,
                weather: bits & 128 != 0,
                playing_game: bits & 256 != 0,
                play_today: bits & 256 != 0,
                has_project: bits & 32 != 0,
                notes_today: bits & 64 != 0,
                mode: None,
            };
            for p in rank(&i) {
                if p.slot != Slot::Strip {
                    assert!(supports(p.id, p.slot), "{:?} in {:?}", p.id, p.slot);
                }
            }
        }
    }
}

use crate::config::Sources;
use crate::layout::{self, Inputs, Placed};
use crate::mode::{self, Mode};
use crate::mood::{Category, Engine, Mood, ProjectInfo};
use crate::note::NoteInfo;
use crate::timer::Timer;
use crate::weather::WeatherFrame;
use serde::Serialize;

/// Critically-ish damped spring, semi-implicit Euler.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
    k: f32,
}

impl Spring {
    pub fn new(x: f32, k: f32) -> Self {
        Self { x, v: 0.0, target: x, k }
    }

    pub fn step(&mut self, dt: f32) {
        let c = 2.0 * self.k.sqrt() * 0.75;
        let a = self.k * (self.target - self.x) - c * self.v;
        self.v += a * dt;
        self.x += self.v * dt;
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f32 / (1u64 << 53) as f32
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Frame {
    pub t: &'static str,
    pub eye: f32,
    pub px: f32,
    pub py: f32,
    pub brow: f32,
    pub mouth: f32,
    pub mouth_open: f32,
    pub blush: f32,
    pub tilt: f32,
    pub bounce: f32,
    pub breathe: f32,
    pub hue: f32,
    pub sat: f32,
    pub hidden: bool,
    pub playing: bool,
    pub llm: bool,
    pub status: String,
    pub title: String,
    pub artist: String,
    pub speech: Option<String>,
    pub food: f32,
    pub pose: &'static str,
    pub mood: Mood,
    pub art_url: String,
    pub position: f32,
    pub length: f32,
    pub timer: Timer,
    pub timer_done: bool,
    pub weather: Option<WeatherFrame>,
    pub agents: Vec<AgentFrame>,
    pub last_done: Option<LastDone>,
    /// Filled in by the daemon, which owns the config.
    pub sources: Sources,
    pub category: &'static str,
    pub app: String,
    /// seconds in the current focus streak (set by the daemon)
    pub focus_secs: f32,
    pub layout: Vec<Placed>,
    pub mode: Option<&'static str>,
    pub mode_suggestion: Option<&'static str>,
    pub project: Option<ProjectInfo>,
    /// An editor is configured, so "Open" can do something.
    pub editor: bool,
    pub notes: Vec<NoteInfo>,
    pub notes_today: u32,
    pub recall: Option<String>,
    pub recall_busy: bool,
    pub recall_ready: bool,
    pub voice: Option<String>,
    pub ollama_up: bool,
    pub ollama_model: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentFrame {
    pub name: String,
    pub busy: bool,
    /// seconds it has been running (0 when idle)
    pub secs: f32,
    pub tokens: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LastDone {
    pub agent: String,
    pub secs: f32,
    pub ago: f32,
}

fn agents(eng: &Engine, now: f64) -> Vec<AgentFrame> {
    let mut names: Vec<String> = ["claude", "codex", "ollama"].iter().map(|s| s.to_string()).collect();
    for k in eng.ctx.llm_busy.keys().chain(eng.ctx.agent_tokens.keys()) {
        if !names.contains(k) {
            names.push(k.clone());
        }
    }
    names
        .into_iter()
        .map(|name| {
            let since = eng.ctx.llm_busy.get(&name).copied();
            AgentFrame {
                busy: since.is_some(),
                secs: since.map(|s| (now - s).max(0.0) as f32).unwrap_or(0.0),
                tokens: eng.ctx.agent_tokens.get(&name).copied().unwrap_or(0),
                name,
            }
        })
        .collect()
}

pub struct Face {
    eye: Spring,
    px: Spring,
    py: Spring,
    brow: Spring,
    mouth: Spring,
    mouth_open: Spring,
    blush: Spring,
    tilt: Spring,
    bounce: Spring,
    hue: f32,
    sat: Spring,
    rng: Rng,
    next_blink: f64,
    blink_until: f64,
    breathe: f32,
}

/// What the creature is doing. Music is a separate overlay (`playing`).
pub fn pose(eng: &Engine, now: f64) -> &'static str {
    if now < eng.cheer_until {
        "cheer"
    } else if let Some(p) = eng.idler.waking_pose().filter(|_| !eng.ctx.idle) {
        // Back from a nap: a yawn, then eyes opening slowly, then the wave.
        p
    } else if now < eng.wave_until {
        "wave"
    } else if now < eng.sideeye_until {
        "sideeye"
    } else if eng.ctx.idle {
        // Only genuine idleness sleeps. Late hours droop the eyes (see
        // Face::update) but never override what you are actually doing.
        "sleep"
    } else if eng.llm_busy() {
        "think"
    } else {
        match eng.ctx.category() {
            Category::Work => "work",
            Category::Watch => "watch",
            Category::Read => "read",
            Category::Social => "social",
            Category::Play => "play",
            Category::Other => eng.idler.pose().unwrap_or("idle"),
        }
    }
}

/// True when nothing is claiming the face, so it may wander off on its own.
fn unoccupied(eng: &Engine, now: f64) -> bool {
    !eng.ctx.idle
        && !eng.ctx.playing
        && !eng.llm_busy()
        && !eng.ctx.timer.running
        && eng.ctx.category() == Category::Other
        && now >= eng.cheer_until
        && now >= eng.wave_until
        && now >= eng.sideeye_until
}

/// Track tint, kept to calm cool hues (cyan through violet) so a song never
/// turns the eyes red.
fn hash_hue(s: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    170.0 + (h % 111) as f32
}

fn wrap_deg(d: f32) -> f32 {
    ((d + 540.0) % 360.0) - 180.0
}

impl Face {
    pub fn new(seed: u64) -> Self {
        Self {
            eye: Spring::new(0.9, 300.0),
            px: Spring::new(0.0, 160.0),
            py: Spring::new(0.0, 160.0),
            brow: Spring::new(0.0, 120.0),
            mouth: Spring::new(0.2, 100.0),
            mouth_open: Spring::new(0.0, 200.0),
            blush: Spring::new(0.0, 60.0),
            tilt: Spring::new(0.0, 60.0),
            bounce: Spring::new(0.0, 220.0),
            hue: 210.0,
            sat: Spring::new(0.0, 30.0),
            rng: Rng(seed | 1),
            next_blink: 2.0,
            blink_until: 0.0,
            breathe: 0.0,
        }
    }

    /// Advance one animation step. `dt` should be small (<= ~1/30 s); callers
    /// with bigger gaps should loop.
    pub fn update(&mut self, eng: &mut Engine, now: f64, dt: f32) {
        let m = eng.mood;
        let sleepy = m.sleepiness;

        // Idle life: reading, surfing, dozing off. A doze cut short startles.
        let free = unoccupied(eng, now);
        let rng = &mut self.rng;
        if eng.idler.tick(free, now, &mut || rng.next()) {
            eng.bounce = true;
        }

        if eng.bounce {
            eng.bounce = false;
            self.bounce.v = -7.0;
        }

        // Blinking: rarer and slower when sleepy.
        if now >= self.next_blink {
            self.blink_until = now + 0.12 + 0.25 * sleepy as f64;
            self.next_blink = now + 2.5 + (self.rng.next() * 3.5 + sleepy * 4.0) as f64;
        }
        let blinking = now < self.blink_until;
        let base_open = 0.9 - 0.55 * sleepy + 0.12 * m.curiosity;
        self.eye.target = if blinking { 0.0 } else { base_open.clamp(0.1, 1.0) };

        // Gaze: follows the cursor, unless something grabs attention.
        let (cx, cy) = eng.ctx.cursor;
        let (mut tx, mut ty) = (cx * 0.7, cy * 0.5);
        let sideeye = now < eng.sideeye_until;
        if sideeye {
            tx = -0.95;
            ty = 0.05;
        } else if now < eng.glance_until {
            tx = 0.85;
            ty = 0.1;
        }
        self.px.target = tx;
        self.py.target = ty;

        // Brow: focus pulls it down, curiosity lifts it.
        let mut brow = -(m.focus - 0.4) * 0.9 + m.curiosity * 0.6;
        if sideeye {
            brow = -0.5;
        }
        self.brow.target = brow.clamp(-1.0, 1.0);

        // Mouth: curve from joy, flatter when sleepy.
        self.mouth.target = ((m.joy - 0.35) * 1.6 - sleepy * 0.3).clamp(-0.6, 1.0);
        let talking = eng.ctx.speech.is_some();
        self.mouth_open.target = if talking { 0.35 + 0.3 * ((now * 12.0).sin() as f32).abs() } else if sleepy > 0.8 { 0.2 } else { 0.0 };
        self.blush.target = ((m.joy - 0.6) * 2.0).clamp(0.0, 1.0);

        // Body language.
        let mut tilt = 0.0;
        if eng.ctx.playing {
            tilt += ((now * 1.6).sin() as f32) * 3.0 * (0.4 + m.energy);
        }
        if now < eng.wave_until {
            tilt += ((now * 14.0).sin() as f32) * 9.0;
        }
        tilt += sleepy * 6.0 * ((now * 0.3).sin() as f32 * 0.5 + 0.5);
        self.tilt.target = tilt;
        self.bounce.target = 0.0;
        self.act_out(eng, now, base_open);

        // Tint follows the track; desaturates when there's nothing playing.
        if let Some((t, a)) = &eng.ctx.track {
            let target = hash_hue(&format!("{t}{a}"));
            self.hue = (self.hue + wrap_deg(target - self.hue) * (dt * 3.0).min(1.0) + 360.0) % 360.0;
        }
        self.sat.target = if eng.ctx.playing { 0.55 } else { 0.0 };

        for s in [
            &mut self.eye, &mut self.px, &mut self.py, &mut self.brow, &mut self.mouth,
            &mut self.mouth_open, &mut self.blush, &mut self.tilt, &mut self.bounce, &mut self.sat,
        ] {
            s.step(dt);
        }
        self.breathe = ((now * std::f64::consts::TAU / 4.0).sin() as f32) * 0.5 + 0.5;
    }

    /// Pose-specific motion layered over the mood-driven targets.
    fn act_out(&mut self, eng: &Engine, now: f64, base_open: f32) {
        let prog = eng.idler.progress(now);
        let t = now as f32;
        match pose(eng, now) {
            "doze" => {
                // Eyelids sink, head nods lower and lower.
                self.eye.target = (base_open * (1.0 - 0.8 * prog)).max(0.08);
                self.py.target = 0.2 + 0.5 * prog + 0.25 * prog * (t * 2.2).sin();
                self.px.target = 0.0;
                self.mouth.target = 0.1;
                self.tilt.target += 6.0 * prog;
            }
            "yawn" => {
                let bell = (std::f32::consts::PI * prog).sin();
                self.eye.target = 0.0;
                self.mouth_open.target = bell.powf(0.7);
                self.brow.target = 0.7 * bell;
                self.py.target = -0.5 * bell;
                self.px.target = 0.0;
                self.tilt.target -= 4.0 * bell;
            }
            "wake" => {
                // Eyes open slowly, still a little glazed.
                let ease = prog * prog * (3.0 - 2.0 * prog);
                self.eye.target = base_open * ease;
                self.blink_until = 0.0;
                self.px.target = 0.3 * (t * 1.4).sin();
                self.py.target = 0.1;
                self.mouth_open.target = 0.0;
                self.mouth.target = 0.25;
            }
            "read" => {
                // Sweep along a line, snap back, step down a line; new page.
                let col = (t * 0.8) % 1.0;
                let row = ((t * 0.8).floor() as i32).rem_euclid(5) as f32;
                self.px.target = -0.8 + 1.6 * col;
                self.py.target = 0.2 + 0.12 * row;
                self.eye.target = base_open * 0.8;
            }
            "browse" => {
                // Scrolling up and down a page, now and then an "ooh".
                self.py.target = 0.6 * (t * 1.1).sin();
                self.px.target = 0.4 * (t * 0.5 + 1.0).sin();
                self.eye.target = base_open.max(0.9);
                if (t * 0.37).sin() > 0.92 {
                    self.mouth_open.target = 0.2;
                }
            }
            _ => {}
        }
    }

    pub fn frame(&self, eng: &Engine, goal: u64, now: f64) -> Frame {
        let status = match (&eng.ctx.track, eng.ctx.playing) {
            (Some((t, a)), true) if !a.is_empty() => format!("♪ {t} — {a}"),
            (Some((t, _)), true) => format!("♪ {t}"),
            _ => String::new(),
        };
        Frame {
            t: "frame",
            eye: self.eye.x.clamp(0.0, 1.1),
            px: self.px.x,
            py: self.py.x,
            brow: self.brow.x,
            mouth: self.mouth.x,
            mouth_open: self.mouth_open.x.max(0.0),
            blush: self.blush.x.clamp(0.0, 1.0),
            tilt: self.tilt.x,
            bounce: self.bounce.x,
            breathe: self.breathe,
            hue: self.hue,
            sat: self.sat.x.clamp(0.0, 1.0),
            hidden: eng.ctx.hidden,
            playing: eng.ctx.playing,
            llm: eng.llm_busy(),
            status,
            title: eng.ctx.track.as_ref().map(|t| t.0.clone()).unwrap_or_default(),
            artist: eng.ctx.track.as_ref().map(|t| t.1.clone()).unwrap_or_default(),
            speech: eng.ctx.speech.as_ref().map(|(s, _)| s.clone()),
            art_url: eng.ctx.art_url.clone(),
            position: eng.ctx.progress.0,
            length: eng.ctx.progress.1,
            timer: eng.ctx.timer,
            timer_done: now < eng.timer_done_until,
            weather: eng.ctx.weather.clone(),
            agents: agents(eng, now),
            last_done: eng.ctx.last_done.as_ref().map(|(a, secs, at)| LastDone {
                agent: a.clone(),
                secs: *secs as f32,
                ago: (now - at).max(0.0) as f32,
            }),
            sources: Sources::default(),
            category: eng.ctx.category().as_str(),
            app: eng.ctx.app.clone(),
            focus_secs: 0.0,
            layout: layout::rank(&Inputs {
                timer_active: eng.ctx.timer.active(),
                ai_busy: eng.llm_busy(),
                tokens_today: eng.ctx.tokens_today > 0,
                playing: eng.ctx.playing,
                has_track: eng.ctx.track.is_some(),
                working: eng.ctx.category() == Category::Work && !eng.ctx.idle,
                idle: eng.ctx.idle,
                weather: eng.ctx.weather.is_some(),
                has_project: eng.ctx.project.is_some(),
                notes_today: eng.ctx.notes_today > 0,
                mode: eng.ctx.mode,
                playing_game: eng.ctx.category() == Category::Play && !eng.ctx.idle,
                play_today: eng.ctx.play_secs > 0.0,
            }),
            project: eng.ctx.project.clone().map(|mut p| {
                if p.next.is_empty() {
                    if let Some(n) = &eng.ctx.next_note {
                        p.next = n.clone();
                    }
                }
                p
            }),
            editor: false,
            notes: eng.ctx.notes.clone(),
            notes_today: eng.ctx.notes_today,
            recall: eng.ctx.recall.clone(),
            recall_busy: eng.ctx.recall_busy,
            recall_ready: eng.ctx.recall_ready,
            voice: eng.ctx.voice.as_ref().filter(|(_, until)| now < *until).map(|(t, _)| t.clone()),
            ollama_up: eng.ctx.ollama.0,
            ollama_model: eng.ctx.ollama.1.clone(),
            mode: eng.ctx.mode.map(Mode::as_str),
            mode_suggestion: mode::suggest(eng.ctx.mode, eng.ctx.category(), eng.ctx.idle, eng.ctx.playing).map(Mode::as_str),
            food: if goal == 0 { 0.0 } else { (eng.ctx.tokens_today as f32 / goal as f32).min(1.0) },
            pose: pose(eng, now),
            mood: eng.mood,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Categories;
    use crate::mood::Classifier;

    #[test]
    fn spring_converges() {
        let mut s = Spring::new(0.0, 120.0);
        s.target = 1.0;
        for _ in 0..300 {
            s.step(1.0 / 60.0);
        }
        assert!((s.x - 1.0).abs() < 0.01);
    }

    #[test]
    fn blinks_happen() {
        let mut eng = Engine::new(Classifier::new(Categories::default()));
        let mut f = Face::new(42);
        let mut min = 1.0f32;
        let dt = 1.0 / 30.0;
        for i in 0..(30 * 20) {
            let now = i as f64 * dt as f64;
            f.update(&mut eng, now, dt);
            min = min.min(f.eye.x);
        }
        assert!(min < 0.2, "eye never closed: {min}");
    }

    #[test]
    fn sleepy_eyes_droop() {
        let mut eng = Engine::new(Classifier::new(Categories::default()));
        eng.mood.sleepiness = 1.0;
        let mut f = Face::new(1);
        let dt = 1.0 / 30.0;
        // Start after the first blink window so we sample the resting pose.
        for i in 0..(30 * 3) {
            f.update(&mut eng, 10.0 + i as f64 * dt as f64, dt);
        }
        assert!(f.eye.target < 0.5);
    }

    #[test]
    fn sideeye_looks_left() {
        let mut eng = Engine::new(Classifier::new(Categories::default()));
        eng.sideeye_until = 100.0;
        let mut f = Face::new(1);
        for i in 0..120 {
            f.update(&mut eng, i as f64 / 30.0, 1.0 / 30.0);
        }
        assert!(f.px.x < -0.7);
    }

    #[test]
    fn unoccupied_face_wanders_and_wakes_gently() {
        let mut e = eng();
        let mut f = Face::new(7);
        let dt = 1.0 / 30.0;
        let mut seen: Vec<&str> = Vec::new();
        let mut max_open_step = 0.0f32;
        let mut prev = f.eye.x;
        for i in 0..(30 * 60 * 15) {
            let now = i as f64 * dt as f64;
            f.update(&mut e, now, dt);
            let p = pose(&e, now);
            if seen.last() != Some(&p) {
                seen.push(p);
            }
            if p == "wake" {
                max_open_step = max_open_step.max(f.eye.x - prev);
            }
            prev = f.eye.x;
        }
        for want in ["read", "browse", "doze", "sleep", "yawn", "wake"] {
            assert!(seen.contains(&want), "never showed {want}: {seen:?}");
        }
        // Eyes open gradually: never more than a few percent per frame.
        assert!(max_open_step < 0.08, "woke too abruptly: {max_open_step}");
    }

    #[test]
    fn working_never_wanders() {
        use crate::event::Event;
        let mut e = eng();
        e.apply(&Event::Focus { app: "kitty".into(), title: String::new() }, 0.0);
        let mut f = Face::new(7);
        for i in 0..(30 * 60 * 5) {
            let now = i as f64 / 30.0;
            f.update(&mut e, now, 1.0 / 30.0);
            assert_eq!(pose(&e, now), "work");
        }
    }

    #[test]
    fn frame_serializes() {
        let eng = Engine::new(Classifier::new(Categories::default()));
        let f = Face::new(1);
        let s = serde_json::to_string(&f.frame(&eng, 1000, 0.0)).unwrap();
        assert!(s.starts_with(r#"{"t":"frame""#));
    }

    fn eng() -> Engine {
        Engine::new(Classifier::new(Categories::default()))
    }

    #[test]
    fn poses_follow_context() {
        use crate::event::{Event, LlmState};
        let mut e = eng();
        assert_eq!(pose(&e, 0.0), "idle");
        e.apply(&Event::Focus { app: "kitty".into(), title: String::new() }, 1.0);
        assert_eq!(pose(&e, 2.0), "work");
        e.apply(&Event::Llm { agent: "claude".into(), state: LlmState::Started }, 3.0);
        assert_eq!(pose(&e, 4.0), "think");
        e.apply(&Event::Llm { agent: "claude".into(), state: LlmState::Finished }, 60.0);
        assert_eq!(pose(&e, 61.0), "cheer");
        assert_eq!(pose(&e, 70.0), "work");
        e.apply(&Event::Idle { idle: true }, 80.0);
        assert_eq!(pose(&e, 81.0), "sleep");
    }

    #[test]
    fn music_at_night_does_not_nap() {
        use crate::event::Event;
        let mut e = eng();
        // Very sleepy hour, but the user is active and listening.
        for _ in 0..600 {
            e.step(1.0, 0.0, 3);
        }
        assert!(e.mood.sleepiness > 0.7);
        e.apply(&Event::Track { title: "a".into(), artist: "b".into(), playing: true, art_url: String::new(), length: 0.0 }, 1.0);
        assert_ne!(pose(&e, 5.0), "sleep");
        e.apply(&Event::Idle { idle: true }, 6.0);
        assert_eq!(pose(&e, 7.0), "sleep");
    }

    #[test]
    fn track_tint_is_never_red() {
        for t in ["Interstellar", "Fever Dream", "x", "Red", "Crimson Tide", "abcdefg"] {
            let h = hash_hue(t);
            assert!((170.0..=280.0).contains(&h), "{t} -> {h}");
        }
    }

    #[test]
    fn frame_carries_timer_agents_and_weather() {
        use crate::event::Event;
        let mut e = eng();
        e.apply(&Event::Timer { action: "start".into(), secs: 900.0 }, 0.0);
        e.apply(&Event::Weather { temp: 21.5, code: 2, hi: 24.0, lo: 17.0 }, 0.0);
        e.apply(&Event::Tokens { agent: "claude".into(), count: 10 }, 0.0);
        let fr = Face::new(1).frame(&e, 1000, 1.0);
        assert!(fr.timer.running && fr.timer.total == 900.0);
        assert_eq!(fr.weather.as_ref().unwrap().icon, "partly");
        assert_eq!(fr.agents[0].name, "claude");
        assert_eq!(fr.agents[0].tokens, 10);
        assert_eq!(fr.agents.len(), 3);
    }
}

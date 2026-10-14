mod memory;
mod server;
mod store;

use chrono::{Local, Timelike};
use hv_collectors::{llm, mpris, project, weather};
use hv_core::config::{expand_home, socket_path};
use hv_core::{Category, Classifier, Config, Cue, Engine, Event, Face, Mode, Source};
use memory::Memory;
use server::{Frames, Input};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use store::Store;
use tokio::sync::{broadcast, mpsc};

const TICK: Duration = Duration::from_millis(33);
const FOCUS_BLOCK_SECS: f64 = 20.0 * 60.0;

struct Brain {
    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    eng: Engine,
    face: Face,
    store: Store,
    memory: Memory,
    track_since: Option<(Instant, String, bool)>,
    last_project: Option<(String, i64)>,
    last_done_seen: f64,
    timer_done_seen: f64,
    blocks_seen: u64,
    blocks_said: u64,
    last_song_day: String,
    late_night_day: String,
    start: Instant,
    last_tick: Instant,
    secs: u64,
    work_streak: f64,
    away: f64,
    block_counted: bool,
    last_speech: Instant,
    ev_tx: mpsc::Sender<Input>,
    media_tx: mpsc::Sender<String>,
}

fn data_path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("homeview").join("day.db")
}

fn state_path() -> std::path::PathBuf {
    data_path().with_file_name("state.json")
}

fn load_mode() -> Option<Mode> {
    let text = std::fs::read_to_string(state_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    Mode::parse(v.get("mode")?.as_str()?)
}

fn save_mode(mode: Option<Mode>) {
    let v = serde_json::json!({ "mode": mode.map(Mode::as_str).unwrap_or("auto") });
    let _ = std::fs::write(state_path(), v.to_string());
}

fn start_of_today() -> i64 {
    use chrono::TimeZone;
    let midnight = Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap_or_default();
    Local.from_local_datetime(&midnight).earliest().map(|d| d.timestamp()).unwrap_or(0)
}

fn memory_path() -> std::path::PathBuf {
    data_path().with_file_name("memory.db")
}

fn today_str() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

/// Set `[sources] <name> = on` in the config file without disturbing the
/// rest of it (comments and ordering are preserved).
fn persist_source(path: &std::path::Path, name: &str, on: bool) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    doc["sources"][name] = toml_edit::value(on);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, doc.to_string())
}

fn cfg_mtime() -> Option<SystemTime> {
    std::fs::metadata(Config::path()).and_then(|m| m.modified()).ok()
}

impl Brain {
    fn new(cfg: Config, store: Store, memory: Memory, ev_tx: mpsc::Sender<Input>, media_tx: mpsc::Sender<String>) -> Self {
        let mut eng = Engine::new(Classifier::new(cfg.categories.clone()));
        eng.ctx.tokens_today = store.get("tokens") as u64;
        eng.ctx.play_secs = store.get("cat.play");
        eng.ctx.mode = load_mode();
        let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7);
        Self {
            cfg,
            cfg_mtime: cfg_mtime(),
            eng,
            face: Face::new(seed),
            store,
            memory,
            track_since: None,
            last_project: None,
            last_done_seen: -1.0,
            timer_done_seen: 0.0,
            blocks_seen: 0,
            blocks_said: 0,
            last_song_day: String::new(),
            late_night_day: String::new(),
            start: Instant::now(),
            last_tick: Instant::now(),
            secs: 0,
            work_streak: 0.0,
            away: 0.0,
            block_counted: false,
            last_speech: Instant::now(),
            ev_tx,
            media_tx,
        }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn source_enabled(&self, s: Source) -> bool {
        match s {
            Source::Mpris => self.cfg.sources.mpris,
            Source::Focus => self.cfg.sources.focus,
            Source::Browser => self.cfg.sources.browser,
            Source::Llm => self.cfg.sources.llm,
            Source::Always => true,
        }
    }

    fn on_event(&mut self, ev: Event) {
        if !self.source_enabled(ev.source()) {
            return;
        }
        match &ev {
            Event::Media { cmd } => {
                let _ = self.media_tx.try_send(cmd.clone());
                return;
            }
            Event::Toggle { source, on } => {
                self.set_source(source, *on);
                return;
            }
            Event::OpenProject => {
                self.open_project();
                return;
            }
            Event::Note { text } => {
                self.add_note(text);
                return;
            }
            Event::Forget { what } => {
                let since = if what == "all" { None } else { Some(start_of_today()) };
                match (self.memory.forget(since), self.memory.forget_moments(since)) {
                    (Ok(n), Ok(m)) => eprintln!("forgot {n} notes and {m} moments"),
                    (Err(e), _) | (_, Err(e)) => eprintln!("forget: {e}"),
                }
                self.refresh_notes();
                return;
            }
            Event::Ask { question } => {
                self.ask(question);
                return;
            }
            _ => {}
        }
        if let Event::Tokens { count, .. } = &ev {
            self.store.add("tokens", *count as f64);
        }
        let now = self.now();
        let is_mode = matches!(ev, Event::Mode { .. });
        self.eng.apply(&ev, now);
        match &ev {
            Event::Track { title, artist, .. } => self.track_since = Some((Instant::now(), format!("{title}\u{1f}{artist}"), false)),
            Event::Project { name, branch, commit, commit_ts, path, .. } => {
                let changed_project = self.last_project.as_ref().map(|(p, _)| p != path).unwrap_or(false);
                let new_commit = self.last_project.as_ref().map(|(p, t)| p == path && t != commit_ts).unwrap_or(false);
                if changed_project {
                    self.record("project", name, branch);
                } else if new_commit && !commit.is_empty() {
                    self.record("commit", commit, name);
                }
                self.last_project = Some((path.clone(), *commit_ts));
            }
            _ => {}
        }
        if is_mode {
            save_mode(self.eng.ctx.mode);
        }
    }

    /// Cues that come from the clock and the day, not from a single event.
    fn small_talk(&mut self) {
        let now = self.now();
        let hour = Local::now().hour();
        let day = today_str();
        // The first song of the day.
        if self.eng.ctx.playing && self.last_song_day != day {
            self.last_song_day = day.clone();
            self.eng.say(Cue::FirstSong, now);
        }
        // Gently, once a night, if you are still active in the small hours.
        if (1..5).contains(&hour) && !self.eng.ctx.idle && self.late_night_day != day && self.secs > 30 {
            self.late_night_day = day;
            self.eng.say(Cue::LateNight, now);
        }
        let blocks = self.store.get("focus_blocks") as u64;
        if blocks > self.blocks_said {
            self.blocks_said = blocks;
            self.eng.say(Cue::FocusBlock, now);
        }
    }

    /// Add a moment to the timeline, only if you have turned memory on.
    fn record(&self, kind: &str, title: &str, detail: &str) {
        if !self.cfg.sources.memory {
            return;
        }
        let project = self.eng.ctx.project.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        if let Err(e) = self.memory.add_moment(chrono::Utc::now().timestamp(), kind, title, detail, &project) {
            eprintln!("memory: {e}");
        }
    }

    /// Called once a second: songs that have played 30s, finished AI tasks, timers, focus blocks.
    fn record_tick(&mut self) {
        if !self.cfg.sources.memory {
            return;
        }
        if let (Some((since, _, recorded)), Some((title, artist))) = (&mut self.track_since, self.eng.ctx.track.clone()) {
            if !*recorded && self.eng.ctx.playing && since.elapsed() >= Duration::from_secs(30) {
                *recorded = true;
                self.record("song", &title, &artist);
            }
        }
        if let Some((agent, dur, at)) = self.eng.ctx.last_done.clone() {
            if at > self.last_done_seen {
                self.last_done_seen = at;
                if dur >= 60.0 {
                    let a = agent.chars().next().map(|c| c.to_uppercase().collect::<String>() + &agent[1..]).unwrap_or(agent);
                    self.record("milestone", &format!("{a} finished a task"), &format!("took {}m", (dur / 60.0).round() as u64));
                }
            }
        }
        if self.eng.timer_done_until > self.timer_done_seen {
            self.timer_done_seen = self.eng.timer_done_until;
            self.record("milestone", "Timer finished", "");
        }
        let blocks = self.store.get("focus_blocks") as u64;
        if blocks > self.blocks_seen {
            self.blocks_seen = blocks;
            self.record("milestone", "Focus block done", "20 minutes");
        }
    }

    /// Everything the timeline tile needs, as one JSON line.
    fn timeline_json(&self) -> String {
        let from = start_of_today();
        let moments = if self.cfg.sources.memory { self.memory.timeline(from, from + 86_400).unwrap_or_default() } else { Vec::new() };
        let count = |k: &str| moments.iter().filter(|m| m.kind == k).count();
        let mut parts = Vec::new();
        for (k, one, many) in [("song", "song", "songs"), ("commit", "commit", "commits"), ("note", "note", "notes"), ("milestone", "milestone", "milestones")] {
            let n = count(k);
            if n > 0 {
                parts.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        serde_json::json!({
            "t": "timeline",
            "enabled": self.cfg.sources.memory,
            "moments": moments,
            "summary": parts.join(", "),
        })
        .to_string()
    }

    /// Ask the local model a question about your day. Answers arrive as Input::RecallDone.
    fn ask(&mut self, question: &str) {
        if self.eng.ctx.recall_busy {
            return;
        }
        let o = &self.cfg.ollama;
        if o.model.trim().is_empty() || !self.cfg.sources.ollama {
            self.eng.ctx.recall = Some("Set a model under [ollama] in config.toml to use Recall.".into());
            return;
        }
        let from = chrono::Utc::now().timestamp() - 86_400;
        let mut log = String::new();
        for m in self.memory.timeline(from, i64::MAX).unwrap_or_default().iter().rev().take(40).rev() {
            let when = chrono::DateTime::from_timestamp(m.ts, 0)
                .map(|d| d.with_timezone(&Local).format("%H:%M").to_string())
                .unwrap_or_default();
            log.push_str(&format!("- {when} {}: {}{}\n", m.kind, m.title, if m.detail.is_empty() { String::new() } else { format!(" ({})", m.detail) }));
        }
        if let Some(p) = &self.eng.ctx.project {
            log.push_str(&format!("- now working in project {} on branch {}\n", p.name, p.branch));
        }
        log.push_str(&format!("- summary: {}\n", store::story(&self.store)));
        let prompt = llm::ask_prompt(question, &log);
        let (host, model) = (o.host.clone(), o.model.clone());
        let tx = self.ev_tx.clone();
        self.eng.ctx.recall_busy = true;
        tokio::spawn(async move {
            let answer = llm::generate(&host, &model, &prompt, 400).await;
            let _ = tx.send(Input::RecallDone(answer)).await;
        });
    }

    /// Save a captured thought together with the song and project of the moment.
    fn add_note(&mut self, text: &str) {
        let text = hv_core::note::clean(text);
        if text.is_empty() {
            return;
        }
        let tags = hv_core::note::parse_tags(&text);
        let track = match &self.eng.ctx.track {
            Some((t, a)) if self.eng.ctx.playing && !a.is_empty() => format!("{t} — {a}"),
            Some((t, _)) if self.eng.ctx.playing => t.clone(),
            _ => String::new(),
        };
        let project = self.eng.ctx.project.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        let ts = chrono::Utc::now().timestamp();
        if let Err(e) = self.memory.add_note(ts, &text, &tags, &track, &project) {
            eprintln!("note: {e}");
            return;
        }
        self.refresh_notes();
        let now = self.now();
        self.eng.say(Cue::NoteSaved, now);
    }

    fn refresh_notes(&mut self) {
        self.eng.ctx.notes = self.memory.recent_notes(3).unwrap_or_default();
        self.eng.ctx.notes_today = self.memory.notes_since(start_of_today()).unwrap_or(0);
        self.eng.ctx.next_note = self.memory.latest_tagged("next").ok().flatten();
    }

    /// Open the current project in the configured editor (no shell involved).
    fn open_project(&self) {
        let Some(p) = &self.eng.ctx.project else { return };
        let mut parts = self.cfg.projects.editor.split_whitespace();
        let Some(program) = parts.next() else {
            eprintln!("open: set [projects] editor in config.toml");
            return;
        };
        let mut cmd = std::process::Command::new(program);
        cmd.args(parts).arg(&p.path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        if let Err(e) = cmd.spawn() {
            eprintln!("open: could not start {program}: {e}");
        }
    }

    /// Flip a source switch live and write it back to config.toml.
    fn set_source(&mut self, name: &str, on: bool) {
        let s = &mut self.cfg.sources;
        match name {
            "mpris" => s.mpris = on,
            "focus" => s.focus = on,
            "browser" => s.browser = on,
            "llm" => s.llm = on,
            "ollama" => s.ollama = on,
            "memory" => s.memory = on,
            _ => return,
        }
        if let Err(e) = persist_source(&Config::path(), name, on) {
            eprintln!("could not save config: {e}");
        }
        self.cfg_mtime = cfg_mtime();
    }

    fn on_tick(&mut self, frames: &Frames) {
        let real_dt = self.last_tick.elapsed().as_secs_f64().min(0.5);
        self.last_tick = Instant::now();
        let now = self.now();
        let hour = Local::now().hour();
        self.eng.step(real_dt, now, hour);
        // Sub-step the springs so a slow tick can't destabilise them.
        let mut rem = real_dt as f32;
        let mut t = now - real_dt;
        while rem > 1e-4 {
            let d = rem.min(1.0 / 30.0);
            t += d as f64;
            self.face.update(&mut self.eng, t, d);
            rem -= d;
        }
        if frames.receiver_count() > 0 {
            let mut f = self.face.frame(&self.eng, self.cfg.llm.daily_token_goal, now);
            f.sources = self.cfg.sources.clone();
            f.focus_secs = self.work_streak as f32;
            f.editor = !self.cfg.projects.editor.trim().is_empty();
            if let Ok(s) = serde_json::to_string(&f) {
                let _ = frames.send(Arc::new(s));
            }
        }
    }

    fn on_second(&mut self) {
        self.secs += 1;
        self.small_talk();
        let now = Local::now();
        match self.store.roll_day(&today_str()) {
            Ok(true) => self.eng.ctx.tokens_today = self.store.get("tokens") as u64,
            Ok(false) => {}
            Err(e) => eprintln!("store: {e}"),
        }
        let idle = self.eng.ctx.idle;
        let cat = self.eng.ctx.category();
        if !idle {
            self.store.add(&format!("cat.{}", cat.as_str()), 1.0);
        }
        if self.eng.ctx.playing && self.cfg.sources.mpris {
            self.store.add("music", 1.0);
        }
        if self.eng.llm_busy() {
            self.store.add("llm", 1.0);
        }
        self.eng.ctx.play_secs = self.store.get("cat.play");
        self.eng.ctx.recall_ready = !self.cfg.ollama.model.trim().is_empty() && self.cfg.sources.ollama;
        self.record_tick();
        if cat == Category::Work && !idle {
            self.work_streak += 1.0;
            self.away = 0.0;
            if self.work_streak >= FOCUS_BLOCK_SECS && !self.block_counted {
                self.block_counted = true;
                self.store.add("focus_blocks", 1.0);
            }
        } else {
            self.away += 1.0;
            if self.away > 60.0 {
                self.work_streak = 0.0;
                self.block_counted = false;
            }
        }
        if self.secs % 30 == 0 {
            self.store.sample_mood(now.hour(), &self.eng.mood);
            if let Err(e) = self.store.flush() {
                eprintln!("store flush: {e}");
            }
        }
        if self.secs % 5 == 0 {
            self.maybe_reload();
            self.maybe_speak();
        }
    }

    fn maybe_reload(&mut self) {
        let m = cfg_mtime();
        if m != self.cfg_mtime {
            self.reload();
        }
    }

    fn reload(&mut self) {
        let (cfg, err) = Config::load();
        if let Some(e) = err {
            eprintln!("{e}; keeping previous config");
            self.cfg_mtime = cfg_mtime();
            return;
        }
        self.eng.set_classifier(Classifier::new(cfg.categories.clone()));
        self.cfg = cfg;
        self.cfg_mtime = cfg_mtime();
        eprintln!("config reloaded");
    }

    fn maybe_speak(&mut self) {
        let o = &self.cfg.ollama;
        if o.speak_every_min == 0 || o.model.is_empty() || !self.cfg.sources.ollama {
            return;
        }
        if self.last_speech.elapsed() < Duration::from_secs(o.speak_every_min * 60) {
            return;
        }
        self.last_speech = Instant::now();
        let summary = store::story(&self.store);
        let (host, model) = (o.host.clone(), o.model.clone());
        let tx = self.ev_tx.clone();
        tokio::spawn(async move {
            if let Some(text) = llm::one_liner(&host, &model, &summary).await {
                let _ = tx.send(Input::Ev(Event::Speech { text })).await;
            }
        });
    }

    fn today(&self) -> String {
        self.store.today(self.cfg.llm.daily_token_goal).to_string()
    }
}

#[tokio::main]
async fn main() {
    let (cfg, err) = Config::load();
    if let Some(e) = err {
        eprintln!("{e}; using defaults");
    }
    let day = today_str();
    let store = match Store::open(&data_path(), &day) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot open day log ({e}); running in memory");
            Store::in_memory(&day).expect("in-memory sqlite")
        }
    };

    let (tx, mut rx) = mpsc::channel::<Input>(1024);
    let (frames, _) = broadcast::channel::<Arc<String>>(8);

    let sock = socket_path();
    {
        let (tx, frames) = (tx.clone(), frames.clone());
        let sock = sock.clone();
        tokio::spawn(async move {
            if let Err(e) = server::serve(&sock, tx, frames).await {
                eprintln!("socket: {e}");
                std::process::exit(1);
            }
        });
    }

    // Collectors push plain events; the brain wraps and filters them.
    let (ev_tx, mut ev_rx) = mpsc::channel::<Event>(256);
    {
        let tx = tx.clone();
        tokio::spawn(async move {
            while let Some(e) = ev_rx.recv().await {
                if tx.send(Input::Ev(e)).await.is_err() {
                    break;
                }
            }
        });
    }
    // Collectors always run; the brain drops events from switched-off
    // sources, so toggling in the UI takes effect without a restart.
    let (media_tx, media_rx) = mpsc::channel::<String>(16);
    tokio::spawn(mpris::run(ev_tx.clone(), media_rx));
    tokio::spawn(llm::tail_sessions(ev_tx.clone(), expand_home(&cfg.llm.claude_dir), expand_home(&cfg.llm.codex_dir)));
    tokio::spawn(llm::poll_ollama(ev_tx.clone(), cfg.ollama.host.clone()));
    tokio::spawn(weather::run(ev_tx.clone()));
    tokio::spawn(project::run(ev_tx.clone()));

    let memory = match Memory::open(&memory_path()) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("cannot open memory ({e}); running in memory");
            Memory::in_memory().expect("in-memory sqlite")
        }
    };
    let mut brain = Brain::new(cfg, store, memory, tx.clone(), media_tx);
    brain.refresh_notes();
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut sec = tokio::time::interval(Duration::from_secs(1));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("sigterm");
    eprintln!("homeviewd listening on {}", sock.display());

    loop {
        tokio::select! {
            Some(inp) = rx.recv() => match inp {
                Input::Ev(e) => brain.on_event(e),
                Input::Today(reply) => { let _ = reply.send(brain.today()); }
                Input::Timeline(reply) => { let _ = reply.send(brain.timeline_json()); }
                Input::RecallDone(ans) => {
                    brain.eng.ctx.recall_busy = false;
                    brain.eng.ctx.recall = Some(ans.unwrap_or_else(|| "I couldn't reach the local model.".to_string()));
                }
                Input::Export(reply) => { let _ = reply.send(brain.memory.export_markdown().unwrap_or_default()); }
                Input::Reload => brain.reload(),
            },
            _ = tick.tick() => brain.on_tick(&frames),
            _ = sec.tick() => brain.on_second(),
            _ = tokio::signal::ctrl_c() => break,
            _ = term.recv() => break,
        }
    }
    if let Err(e) = brain.store.flush() {
        eprintln!("final flush: {e}");
    }
    let _ = std::fs::remove_file(&sock);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persist_keeps_comments_and_other_keys() {
        let p = std::env::temp_dir().join(format!("hv-cfg-{}.toml", std::process::id()));
        std::fs::write(&p, "# my notes\nface = 1\n[sources]\nmpris = true # keep\n").unwrap();
        persist_source(&p, "mpris", false).unwrap();
        persist_source(&p, "browser", true).unwrap();
        let out = std::fs::read_to_string(&p).unwrap();
        assert!(out.contains("# my notes"));
        assert!(out.contains("mpris = false"));
        assert!(out.contains("browser = true"));
        let cfg = Config::parse(&out).unwrap();
        assert!(!cfg.sources.mpris && cfg.sources.browser);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn mode_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("hv-mode-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("homeview")).unwrap();
        std::env::set_var("XDG_DATA_HOME", &dir);
        assert_eq!(load_mode(), None);
        save_mode(Some(Mode::Think));
        assert_eq!(load_mode(), Some(Mode::Think));
        save_mode(None);
        assert_eq!(load_mode(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_creates_missing_file() {
        let p = std::env::temp_dir().join(format!("hv-cfg-new-{}/c.toml", std::process::id()));
        persist_source(&p, "llm", false).unwrap();
        assert!(!Config::parse(&std::fs::read_to_string(&p).unwrap()).unwrap().sources.llm);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}

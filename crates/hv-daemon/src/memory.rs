//! What you chose to keep: notes (and, later, moments). One small SQLite file
//! on your machine. Notes are things you typed on purpose, so they are always
//! stored; anything collected automatically is opt-in elsewhere.

use hv_core::note::NoteInfo;
use rusqlite::{params, Connection};
use std::path::Path;

pub struct Memory {
    conn: Connection,
}

/// One entry on the timeline: a song, a commit, a note, a milestone.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Moment {
    pub ts: i64,
    /// song | commit | project | note | milestone
    pub kind: String,
    pub title: String,
    pub detail: String,
}

const MAX_PER_DAY: i64 = 400;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes (
    id INTEGER PRIMARY KEY,
    ts INTEGER NOT NULL,
    text TEXT NOT NULL,
    tags TEXT NOT NULL DEFAULT ' ',
    track TEXT NOT NULL DEFAULT '',
    project TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS notes_ts ON notes(ts);
CREATE TABLE IF NOT EXISTS moments (
    id INTEGER PRIMARY KEY,
    ts INTEGER NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT '',
    project TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS moments_ts ON moments(ts);
";

impl Memory {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn add_note(&self, ts: i64, text: &str, tags: &[String], track: &str, project: &str) -> rusqlite::Result<()> {
        // Tags are stored space-padded (" next idea ") so a tag can be matched whole.
        let packed = format!(" {} ", tags.join(" "));
        self.conn.execute(
            "INSERT INTO notes (ts, text, tags, track, project) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![ts, text, packed, track, project],
        )?;
        Ok(())
    }

    fn rows(&self, sql: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<NoteInfo>> {
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map(p, |r| {
            let tags: String = r.get(2)?;
            Ok(NoteInfo {
                ts: r.get(0)?,
                text: r.get(1)?,
                tags: tags.split_whitespace().map(str::to_string).collect(),
                track: r.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn recent_notes(&self, n: usize) -> rusqlite::Result<Vec<NoteInfo>> {
        self.rows("SELECT ts, text, tags, track FROM notes ORDER BY ts DESC, id DESC LIMIT ?1", params![n as i64])
    }

    pub fn notes_since(&self, ts: i64) -> rusqlite::Result<u32> {
        self.conn.query_row("SELECT COUNT(*) FROM notes WHERE ts >= ?1", params![ts], |r| r.get::<_, i64>(0)).map(|n| n as u32)
    }

    /// The text of the newest note carrying `tag` (without the tag itself).
    pub fn latest_tagged(&self, tag: &str) -> rusqlite::Result<Option<String>> {
        let pat = format!("% {tag} %");
        let mut v = self.rows("SELECT ts, text, tags, track FROM notes WHERE tags LIKE ?1 ORDER BY ts DESC, id DESC LIMIT 1", params![pat])?;
        Ok(v.pop().map(|n| strip_tag(&n.text, tag)))
    }

    /// Delete notes at or after `since` (None deletes everything). Returns how many.
    pub fn forget(&self, since: Option<i64>) -> rusqlite::Result<usize> {
        match since {
            Some(ts) => self.conn.execute("DELETE FROM notes WHERE ts >= ?1", params![ts]),
            None => self.conn.execute("DELETE FROM notes", []),
        }
    }

    /// Record a moment unless the same thing was just recorded (within 5 minutes)
    /// or the day is already full. Returns whether it was stored.
    pub fn add_moment(&self, ts: i64, kind: &str, title: &str, detail: &str, project: &str) -> rusqlite::Result<bool> {
        let recent: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM moments WHERE kind = ?1 AND title = ?2 AND ts >= ?3",
            params![kind, title, ts - 300],
            |r| r.get(0),
        )?;
        if recent > 0 {
            return Ok(false);
        }
        let today: i64 = self.conn.query_row("SELECT COUNT(*) FROM moments WHERE ts >= ?1", params![ts - 86_400], |r| r.get(0))?;
        if today >= MAX_PER_DAY {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO moments (ts, kind, title, detail, project) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![ts, kind, title, detail, project],
        )?;
        Ok(true)
    }

    /// Moments and notes in [from, to), oldest first.
    pub fn timeline(&self, from: i64, to: i64) -> rusqlite::Result<Vec<Moment>> {
        let mut out: Vec<Moment> = Vec::new();
        let mut st = self.conn.prepare("SELECT ts, kind, title, detail FROM moments WHERE ts >= ?1 AND ts < ?2")?;
        let rows = st.query_map(params![from, to], |r| Ok(Moment { ts: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, detail: r.get(3)? }))?;
        for r in rows {
            out.push(r?);
        }
        let mut st = self.conn.prepare("SELECT ts, text, track FROM notes WHERE ts >= ?1 AND ts < ?2")?;
        let rows = st.query_map(params![from, to], |r| Ok(Moment { ts: r.get(0)?, kind: "note".into(), title: r.get(1)?, detail: r.get(2)? }))?;
        for r in rows {
            out.push(r?);
        }
        out.sort_by_key(|m| m.ts);
        Ok(out)
    }

    /// Delete moments at or after `since` (None deletes all). Returns how many.
    pub fn forget_moments(&self, since: Option<i64>) -> rusqlite::Result<usize> {
        match since {
            Some(ts) => self.conn.execute("DELETE FROM moments WHERE ts >= ?1", params![ts]),
            None => self.conn.execute("DELETE FROM moments", []),
        }
    }

    pub fn export_markdown(&self) -> rusqlite::Result<String> {
        let notes = self.rows("SELECT ts, text, tags, track FROM notes ORDER BY ts ASC, id ASC", [])?;
        let mut out = String::from("# Homeview notes\n\n");
        let moments = self.timeline(0, i64::MAX).unwrap_or_default().into_iter().filter(|m| m.kind != "note").collect::<Vec<_>>();
        for n in notes {
            let when = chrono::DateTime::from_timestamp(n.ts, 0)
                .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_default();
            out.push_str(&format!("- {when}  {}", n.text));
            if !n.track.is_empty() {
                out.push_str(&format!("  (listening: {})", n.track));
            }
            out.push('\n');
        }
        if !moments.is_empty() {
            out.push_str("\n## Timeline\n\n");
            for m in moments {
                let when = chrono::DateTime::from_timestamp(m.ts, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_default();
                out.push_str(&format!("- {when}  [{}] {}", m.kind, m.title));
                if !m.detail.is_empty() {
                    out.push_str(&format!(" ({})", m.detail));
                }
                out.push('\n');
            }
        }
        Ok(out)
    }
}

/// "ship the popup #next" -> "ship the popup"
pub fn strip_tag(text: &str, tag: &str) -> String {
    text.split_whitespace()
        .filter(|w| w.strip_prefix('#').map(|t| !t.eq_ignore_ascii_case(tag)).unwrap_or(true))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn stores_and_returns_notes_newest_first() {
        let m = Memory::in_memory().unwrap();
        m.add_note(100, "first", &[], "", "").unwrap();
        m.add_note(200, "second #idea", &tags(&["idea"]), "Song — Artist", "homeview").unwrap();
        let r = m.recent_notes(5).unwrap();
        assert_eq!(r[0].text, "second #idea");
        assert_eq!(r[0].tags, vec!["idea"]);
        assert_eq!(r[0].track, "Song — Artist");
        assert_eq!(r[1].text, "first");
        assert_eq!(m.notes_since(150).unwrap(), 1);
    }

    #[test]
    fn latest_tagged_matches_whole_tags_only() {
        let m = Memory::in_memory().unwrap();
        m.add_note(1, "ship it #next", &tags(&["next"]), "", "").unwrap();
        m.add_note(2, "not this #nextweek", &tags(&["nextweek"]), "", "").unwrap();
        assert_eq!(m.latest_tagged("next").unwrap().as_deref(), Some("ship it"));
        assert_eq!(m.latest_tagged("missing").unwrap(), None);
    }

    #[test]
    fn forget_deletes_by_day_or_everything() {
        let m = Memory::in_memory().unwrap();
        m.add_note(10, "old", &[], "", "").unwrap();
        m.add_note(500, "today", &[], "", "").unwrap();
        assert_eq!(m.forget(Some(100)).unwrap(), 1);
        assert_eq!(m.recent_notes(5).unwrap().len(), 1);
        assert_eq!(m.forget(None).unwrap(), 1);
        assert!(m.recent_notes(5).unwrap().is_empty());
    }

    #[test]
    fn export_lists_notes_with_the_song() {
        let m = Memory::in_memory().unwrap();
        m.add_note(1_700_000_000, "an idea", &[], "Song — Artist", "").unwrap();
        let md = m.export_markdown().unwrap();
        assert!(md.starts_with("# Homeview notes"));
        assert!(md.contains("an idea"));
        assert!(md.contains("listening: Song — Artist"));
    }

    #[test]
    fn moments_dedupe_and_merge_with_notes_in_order() {
        let m = Memory::in_memory().unwrap();
        assert!(m.add_moment(1000, "song", "Like A God", "The Weeknd", "").unwrap());
        // the same song again within 5 minutes is not a new moment
        assert!(!m.add_moment(1100, "song", "Like A God", "The Weeknd", "").unwrap());
        assert!(m.add_moment(1500, "commit", "Phase 4", "", "homeview").unwrap());
        m.add_note(1200, "an idea", &[], "Like A God — The Weeknd", "").unwrap();
        let t = m.timeline(0, 2000).unwrap();
        let kinds: Vec<_> = t.iter().map(|x| x.kind.as_str()).collect();
        assert_eq!(kinds, vec!["song", "note", "commit"]);
        assert_eq!(t[1].detail, "Like A God — The Weeknd");
        // a later repeat is allowed
        assert!(m.add_moment(1400 + 400, "song", "Like A God", "The Weeknd", "").unwrap());
    }

    #[test]
    fn forgetting_clears_moments_and_export_lists_them() {
        let m = Memory::in_memory().unwrap();
        m.add_moment(1_700_000_000, "milestone", "Claude finished a task", "took 3m", "").unwrap();
        assert!(m.export_markdown().unwrap().contains("[milestone] Claude finished a task"));
        assert_eq!(m.forget_moments(None).unwrap(), 1);
        assert!(m.timeline(0, i64::MAX).unwrap().is_empty());
    }

    #[test]
    fn strip_tag_removes_only_that_tag() {
        assert_eq!(strip_tag("ship it #next #idea", "next"), "ship it #idea");
    }
}

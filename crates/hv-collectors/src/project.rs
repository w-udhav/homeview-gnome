//! "What am I building?" The current project is the one in your most recent
//! Claude Code session (its `cwd`), with branch, last commit and changed files
//! read from git. Everything is local and read-only.

use hv_core::{config::expand_home, Config, Event};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tokio::process::Command;
use tokio::sync::mpsc::Sender;

const TICK: Duration = Duration::from_secs(30);
const GIT_TIMEOUT: Duration = Duration::from_secs(2);
const TAIL_BYTES: u64 = 64 * 1024;

/// The `cwd` of the last line that has one. Session files are JSON lines and
/// every message records the directory it ran in.
pub fn cwd_from_tail(text: &str) -> Option<String> {
    for line in text.lines().rev() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if let Some(c) = v.get("cwd").and_then(|c| c.as_str()) {
            if !c.is_empty() {
                return Some(c.to_string());
            }
        }
    }
    None
}

/// First unchecked task (`- [ ] text`) in a markdown file.
pub fn first_unchecked(md: &str) -> Option<String> {
    for line in md.lines() {
        let t = line.trim_start();
        let rest = t.strip_prefix("- [ ]").or_else(|| t.strip_prefix("* [ ]"));
        if let Some(r) = rest {
            let task = r.trim();
            if !task.is_empty() {
                return Some(task.chars().take(140).collect());
            }
        }
    }
    None
}

fn newest_session(root: &Path) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for dir in std::fs::read_dir(root).ok()?.flatten() {
        let Ok(files) = std::fs::read_dir(dir.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "jsonl") {
                if let Ok(m) = f.metadata().and_then(|m| m.modified()) {
                    if best.as_ref().map_or(true, |(t, _)| m > *t) {
                        best = Some((m, p));
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn read_tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Current project directory: the pinned one, else the newest Claude Code session's cwd.
pub fn current_dir(pinned: &str, claude_dir: &Path) -> Option<PathBuf> {
    if !pinned.trim().is_empty() {
        let p = expand_home(pinned.trim());
        return p.is_dir().then_some(p);
    }
    let session = newest_session(claude_dir)?;
    let cwd = cwd_from_tail(&read_tail(&session)?)?;
    let p = PathBuf::from(cwd);
    p.is_dir().then_some(p)
}

async fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = tokio::time::timeout(
        GIT_TIMEOUT,
        Command::new("git").arg("-C").arg(dir).args(args).kill_on_drop(true).output(),
    )
    .await
    .ok()?
    .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn next_task(dir: &Path) -> Option<String> {
    for name in ["NEXT.md", "TODO.md", "ROADMAP.md"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
            if let Some(t) = first_unchecked(&text) {
                return Some(t);
            }
        }
    }
    None
}

pub async fn snapshot(dir: &Path) -> Option<Event> {
    // A session often starts in a subfolder; the project is the repository root.
    let root = match git(dir, &["rev-parse", "--show-toplevel"]).await {
        Some(top) if !top.is_empty() => PathBuf::from(top),
        _ => dir.to_path_buf(),
    };
    let dir = root.as_path();
    let name = dir.file_name()?.to_string_lossy().into_owned();
    // Not a git repo: still show the project, just without git facts.
    let branch = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).await.unwrap_or_default();
    let (commit, commit_ts) = match git(dir, &["log", "-1", "--format=%ct%x1f%s"]).await {
        Some(s) => match s.split_once('\u{1f}') {
            Some((ts, subj)) => (subj.chars().take(120).collect::<String>(), ts.parse::<i64>().unwrap_or(0)),
            None => (String::new(), 0),
        },
        None => (String::new(), 0),
    };
    let dirty = git(dir, &["status", "--porcelain"]).await.map(|s| s.lines().count() as u32).unwrap_or(0);
    Some(Event::Project { name, branch, commit, commit_ts, dirty, next: next_task(dir).unwrap_or_default(), path: dir.to_string_lossy().into_owned() })
}

pub async fn run(tx: Sender<Event>) {
    loop {
        let (cfg, _) = Config::load();
        if cfg.projects.enabled {
            let claude = expand_home(&cfg.llm.claude_dir);
            if let Some(dir) = current_dir(&cfg.projects.pinned, &claude) {
                if let Some(ev) = snapshot(&dir).await {
                    if tx.send(ev).await.is_err() {
                        return;
                    }
                }
            }
        }
        tokio::time::sleep(TICK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cwd_is_taken_from_the_last_line_that_has_one() {
        let text = "{\"type\":\"user\",\"cwd\":\"/old\"}\n{\"type\":\"assistant\"}\n{\"cwd\":\"/home/me/app\"}\nnot json\n";
        assert_eq!(cwd_from_tail(text).as_deref(), Some("/home/me/app"));
        assert_eq!(cwd_from_tail("{\"a\":1}\n"), None);
    }

    #[test]
    fn first_unchecked_task() {
        let md = "# Plan\n- [x] done\n  - [ ] write the parser\n- [ ] ship\n";
        assert_eq!(first_unchecked(md).as_deref(), Some("write the parser"));
        assert_eq!(first_unchecked("- [x] all done\n"), None);
        assert_eq!(first_unchecked("* [ ] star bullets too").as_deref(), Some("star bullets too"));
    }

    #[test]
    fn newest_session_wins_and_pinned_overrides() {
        let root = std::env::temp_dir().join(format!("hv-proj-{}", std::process::id()));
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let a = root.join("claude/-a");
        let b = root.join("claude/-b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("1.jsonl"), format!("{{\"cwd\":\"{}\"}}\n", root.join("gone").display())).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(b.join("2.jsonl"), format!("{{\"cwd\":\"{}\"}}\n", work.display())).unwrap();
        assert_eq!(current_dir("", &root.join("claude")), Some(work.clone()));
        assert_eq!(current_dir(work.to_str().unwrap(), &root.join("claude")), Some(work));
        assert_eq!(current_dir("/definitely/not/here", &root.join("claude")), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn snapshot_reads_git_facts() {
        let dir = std::env::temp_dir().join(format!("hv-git-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C").arg(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .output()
                .unwrap()
        };
        sh(&["init", "-q", "-b", "main"]);
        std::fs::create_dir_all(dir.join("sub/deeper")).unwrap();
        std::fs::write(dir.join("a.txt"), "x").unwrap();
        std::fs::write(dir.join("TODO.md"), "- [x] a\n- [ ] the next thing\n").unwrap();
        sh(&["add", "."]);
        sh(&["commit", "-q", "-m", "first commit"]);
        std::fs::write(dir.join("b.txt"), "y").unwrap();
        // Starting from a subfolder still reports the repository root.
        match snapshot(&dir.join("sub/deeper")).await {
            Some(Event::Project { name, path, branch, commit, dirty, next, commit_ts }) => {
                assert_eq!(name, dir.file_name().unwrap().to_string_lossy());
                assert!(std::path::Path::new(&path).ends_with(dir.file_name().unwrap()));
                assert_eq!(branch, "main");
                assert_eq!(commit, "first commit");
                assert_eq!(dirty, 1);
                assert_eq!(next, "the next thing");
                assert!(commit_ts > 1_700_000_000);
            }
            other => panic!("unexpected {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

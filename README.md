# Homeview

A pair of expressive eyes in your GNOME panel that react to what you are actually doing: the song playing, the app and site in focus, Claude Code / Codex / Ollama activity, and whether you have gone idle. Hover for a frosted-glass card (follows your light/dark setting) with music controls, a timer, weather, AI activity and a picture of your day. Almost everything stays on your machine (see Privacy).

```
 GNOME Shell extension (draws the eyes and the popup, reports focus/idle/pointer)
        │  JSON lines over $XDG_RUNTIME_DIR/homeview.sock
 homeviewd (mood engine, springs, day log)   ◄── hv emit … (hooks, scripts)
        ▲                                    ◄── browser extension → hv native-host
 collectors: MPRIS · Claude/Codex jsonl tail · Ollama
```

GNOME has no layer-shell, so the UI is a thin shell extension and all logic lives in the Rust daemon.

## Screenshots

The popup is a bento grid. The daemon decides which tile is the big one from what you are doing right now. These were rendered in a test GNOME Shell (dark and light), with a made-up cover and sample data.

| Music playing | A timer | Working |
|---|---|---|
| ![Now Playing with the cover filling the tile](docs/screenshots/popup-music.png) | ![Timer with a segmented progress track](docs/screenshots/popup-timer.png) | ![Focus tile with the current streak](docs/screenshots/popup-focus.png) |

| An AI agent working | Light appearance |
|---|---|
| ![AI activity as the big tile](docs/screenshots/popup-ai.png) | ![The same popup in the light appearance](docs/screenshots/popup-light.png) |

The face in the top bar changes with what you are doing. Idle, working, thinking (an AI is busy), watching, reading, scrolling, distracted, napping, celebrating, welcoming you back, listening to music, and offline:

![The mascot's expressions](docs/screenshots/mascot-expressions.png)


## Install

Needs Rust (`sudo pacman -S rustup && rustup default stable`), GNOME Shell 48–50.

```bash
scripts/install.sh
# log out/in once, then
gnome-extensions enable homeview@local
```

Develop without logging out (nested shell):

```bash
cargo run -p hv-daemon &
dbus-run-session -- gnome-shell --devkit --wayland   # older GNOME: --nested
```

## Claude Code hooks

Add to `~/.claude/settings.json` so the face reacts the moment Claude starts, finishes, or asks for input:

```json
{
  "hooks": {
    "UserPromptSubmit": [{"hooks": [{"type": "command", "command": "hv emit llm claude started"}]}],
    "Stop":             [{"hooks": [{"type": "command", "command": "hv emit llm claude finished"}]}],
    "Notification":     [{"hooks": [{"type": "command", "command": "hv emit llm claude input"}]}]
  }
}
```

`hv emit` exits 0 and stays silent when the daemon is down, so hooks never break.

## Browser

Load `browser/extension` (unpacked in Chromium-family, temporary add-on in Firefox), then `scripts/install-browser-host.sh [chromium-extension-id]`. Only the **domain** of the active tab is sent.

## The popup

A bento grid of frosted-glass tiles. The glass blurs whatever is behind it, windows included, and follows your light/dark setting. A small companion strip at the top shows the face, what it sees, and the four modes.

The daemon ranks what matters right now and decides which tile gets the big slot, so the popup changes with what you are doing:

| Right now | Big tile |
|---|---|
| A timer is running | Timer |
| Music is playing | Now Playing |
| An AI agent is working | Assistant |
| You are in a work app | Project |
| You are in a game | Play |
| You are idle | Your day |

The layout is decided when you open the popup, so tiles never move under your pointer.

Tiles: **Now Playing** (cover fills the tile, scrubber, transport over MPRIS), **Timer**, **Project**, **Assistant**, **On my mind** (notes), **Your day** (timeline), **Play**, **Weather** (opt in), and a strip of toggles.

### Modes

Listen, Build, Think and Play bias the ranking toward the tiles that belong to them (`hv mode build`, or the buttons in the strip; tap the active one to go back to auto). A mode never moves the layout on its own: Homeview only *suggests* a switch ("Switch to Build?") when your context differs from the mode you picked. A running timer always wins.

### Project

The Project tile follows your newest Claude Code session (its working directory, resolved to the git repository root), or a directory you pin under `[projects]`. It shows the branch, changed files, last commit, your next task (the first unchecked `- [ ]` in `NEXT.md`, `TODO.md` or `ROADMAP.md`, or a note tagged `#next`), how long you have been in flow, and, if you set `[projects] editor`, an "Open in editor" button.

### Quick capture

Press **Super+Alt+N** (or run `hv capture`) to save a thought without leaving what you are doing. Tags like `#idea` and `#next` are picked up, and each note remembers the song and project of the moment. `hv note "text"`, `hv export` (markdown) and `hv forget today|all` work from the terminal. The shortcut is loaded at login; until then use `hv capture`.

**Voice notes.** `hv voice [seconds]` records from the default microphone (up to 15 s), transcribes it locally with [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and saves the text as a note. Run it again to stop early; bind it to a key in GNOME Settings. Audio is deleted right after transcription and never leaves your machine. It needs `whisper-cli` on your `PATH` and a model at `~/.local/share/homeview/models/ggml-base.en.bin` (override with `HV_WHISPER_MODEL` / `HV_WHISPER_BIN`).

### Memory (opt in)

`hv source memory on` keeps a local timeline of songs you played for 30 seconds or more, commits, project switches, finished AI tasks, timers and focus blocks, shown in the Your day tile next to your notes. It is **off by default**. With a model set under `[ollama]`, the Assistant's **Recall** button (or `hv recall`, `hv ask "..."`) answers questions about your day using only that local timeline.

## Developing the UI without logging out

GNOME caches extension code until you log in again. The popup works around that:

```bash
scripts/reload-ui.sh
```

copies your edited files over and tells the running shell to load them from a fresh location. It covers `card.js`, `face.js`, `robot.js`, `ui/*.js` and `stylesheet.css`. Edits to `extension.js` itself still need a logout. Daemon changes (`cargo`, the ranking rules in `crates/hv-core/src/layout.rs`) need only `scripts/install.sh`.

## Hide for screen sharing

`hv toggle` hides the face. Bind it in GNOME: Settings → Keyboard → Custom Shortcuts → command `hv toggle`.

## Config

`~/.config/homeview/config.toml`, see `config.example.toml`. Toggle any source, set categories, and optional Ollama one-liners. Reloads live.

## Privacy

- By default only aggregates are stored (minutes per category, token totals, focus blocks, hourly mood). No raw activity log.
- **Notes** you capture are stored locally with their tags and the song and project of the moment, because you typed them on purpose. `hv forget` deletes them.
- **Memory** (off by default) stores song titles, commit subjects and milestones locally. `hv source memory off` stops it, `hv forget all` erases it.
- The Project tile reads your newest Claude Code session folder and runs read-only `git` commands there.
- Domains, never URLs. Window titles are used for classification in memory and never stored.
- Every source can be switched off; the socket is user-only (0600).
- **Weather** is the one exception: when you enable it, your coordinates go to Open-Meteo. It is off by default.
- **Album art** is fetched from the image URL your player already advertises (e.g. a video site's thumbnail CDN) and cached under `~/.cache/homeview/art`.

## CLI

`hv emit …`, `hv mode <listen|build|think|play|auto>`, `hv note <text>`, `hv capture`, `hv voice [secs]`, `hv ask <question>`, `hv recall`, `hv timeline`, `hv export`, `hv forget <today|all>`, `hv open`, `hv timer <15m|pause|resume|cancel|add 5m>`, `hv media <play|next|prev|seek N>`, `hv source <mpris|focus|browser|llm|ollama> <on|off>`, `hv hide|show|toggle`, `hv say <text>`, `hv today`, `hv status`, `hv reload`.

## Test

```bash
cargo test --workspace
```

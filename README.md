# Waifu Desktop 🌸

An AI anime companion that lives right on your desktop, **no browser required**.
Written in pure Rust: the window and UI use [eframe/egui](https://github.com/emilk/egui) and render on the GPU
through wgpu (Metal on macOS, DX12 on Windows). **No WebView, no Chromium.**

- Transparent, always-on-top character you can drag around, poke, and zoom
- Breathing, blinking, facial expressions and lip-sync for layered characters; full-motion clips for video characters
- Streaming chat with Claude (Anthropic), Google Gemini, OpenAI, or any OpenAI-compatible server (Ollama, LM Studio,
  OpenRouter…)
- Vietnamese, English and Japanese UI and replies
- Click-through on transparent areas (macOS and Windows)

## Contents

- [Requirements](#requirements)
- [Quick start](#quick-start)
- [AI provider and API key](#ai-provider-and-api-key)
- [Usage](#usage)
- [Languages](#languages)
- [Characters](#characters)
- [Configuration](#configuration)
- [Performance](#performance)
- [Project layout](#project-layout)
- [Development](#development)
- [Roadmap](#roadmap)
- [Security](#security)
- [License](#license)

## Requirements

- Rust 1.95 or newer (`rustup update`)
- macOS (primary target), Windows, or Linux (X11/Wayland)
- An API key for a cloud model, **or** a local model server such as [Ollama](https://ollama.com) (no key needed)

## Quick start

```bash
git clone https://github.com/sonnh96/waifu-desktop.git
cd waifu-desktop
cargo run --release
```

On first launch the app creates a config file:

| OS | Path |
|---|---|
| macOS | `~/Library/Application Support/waifu-desktop/config.toml` |
| Linux | `~/.config/waifu-desktop/config.toml` |
| Windows | `%APPDATA%\waifu-desktop\config.toml` |

Then right-click the character → **⚙ AI & API key settings** to pick a provider and paste your key.

## AI provider and API key

Right-click the character → **⚙ AI & API key settings**:

| Field | Meaning |
|---|---|
| Provider | `Anthropic (Claude)`, `Google (Gemini)` or `OpenAI-compatible`. Switching fills in the default URL, model and key variable |
| Model | Model name, e.g. `claude-haiku-5-5`, `gemini-3.5-flash-lite`, `gpt-4o-mini`, `qwen2.5:7b` |
| API URL | Base URL of the API |
| API key | Stored in `config.toml`. Leave empty to read it from the environment variable shown in the hint |

**Save** writes the `[llm]` section of `config.toml` (comments and other settings are kept) and applies immediately.
Switching provider clears the key field, so a key is never sent to a different provider by accident.

Getting a key:

| Provider | Where | Environment variable |
|---|---|---|
| Anthropic | <https://console.anthropic.com> | `ANTHROPIC_API_KEY` |
| Google Gemini | <https://aistudio.google.com/apikey> | `GEMINI_API_KEY` |
| OpenAI | <https://platform.openai.com/api-keys> | `OPENAI_API_KEY` |

Prefer environment variables if you don't want the key on disk:

```bash
export GEMINI_API_KEY=...        # or ANTHROPIC_API_KEY / OPENAI_API_KEY
cargo run --release
```

**Fully offline and free**: install [Ollama](https://ollama.com), run `ollama pull qwen2.5:7b`, then in settings choose
`OpenAI-compatible`, URL `http://localhost:11434/v1`, model `qwen2.5:7b`. Local servers need no key.

## Usage

| Action | Result |
|---|---|
| Drag the character | Move it (position is remembered); on macOS you can drag until the head touches the menu bar |
| Click head / body | The character reacts; poke too often and she gets grumpy |
| Click chest | A damped bounce, then a shy or annoyed reaction |
| **Cmd/Ctrl + scroll** (or pinch) over the character, **Cmd/Ctrl +/-** | Zoom in / out (saved to `config.toml`) |
| Hover the character → 💬 button, or press **Enter** | Open the chat box |
| **Esc** | Close the chat box or the settings panel |
| Right-click | Menu: chat, clear conversation, switch character, language, size slider, always on top, AI settings, open config folder, quit |

Transparent areas around the character **pass clicks through** to the app underneath (macOS and Windows).

Ask the character to do things in plain language ("wave", "spin around", "bow", "dance"…). The model is asked to
insert action tags; if it forgets, the app detects keywords itself (`llm::detect_action`), even when the model is
unreachable.

### Typing Vietnamese

macOS Telex/VNI input methods keep the current word as an underlined composition. Pressing space commits the word but
swallows the space key itself (the app only sees the key release), so "xin chào" would become "xinchào". The app detects
a key released right after a commit that it never saw pressed and replays it: space and punctuation become text, Enter
becomes Enter (one Enter both commits and sends). Text arriving mid-composition is held until the commit finishes
(`ImeOrder` in `app.rs`). If another input method still misbehaves, record the events with
`WAIFU_LOG_IME=1 cargo run --release 2> ime.log` and open an issue (the log contains what you typed; review it first).

## Languages

`language = "vi" | "en" | "ja"` in `config.toml` (or right-click → 🌐 Language) selects:

- the menu, chat box and error messages;
- the reply language: a final line in the system prompt forces it, even when the persona is written in Vietnamese;
- greetings and poke reactions. Lines under `[persona]` are in `persona.language` (default `"vi"`). For other
  languages the app uses `[persona.en]` / `[persona.ja]` when the character has them, falling back to built-in lines:

```toml
[persona.en]
greeting = "Hi, I'm Nami! Right-click me for the menu, or press 💬 to chat."
poke_head = ["[happy] Hehe, that tickles!"]

[persona.ja]
greeting = "こんにちは、ナミだよ！"
```

Japanese text uses Hiragino on macOS, Noto Sans CJK on Linux, and Yu Gothic/Meiryo on Windows. With a Japanese input
method, the Enter that confirms a conversion does not send; press Enter again to send.

## Characters

| Folder | Type | Notes |
|---|---|---|
| `assets/characters/uma` | Layered PNG | Default, embedded in the binary |
| `assets/characters/miu` | Layered SVG | Set `character = "miu"` |
| `assets/characters/nami_video` | Video clips | ~124 MB, **not in git** (see `.gitignore`). Set `character = "nami_video"` |

Switch at any time with right-click → **👤 Switch character**.

### Layered characters (Uma, Miu)

Layers are rasterized once at screen resolution and animated on the GPU: breathing, head sway, blinking, expressions,
lip-sync while text streams in. The model starts sentences with tags such as `[happy]` or `[shy]` to drive expressions;
tags are parsed even when split across stream chunks.

Uma is a single painting, so her `character.toml` sets `head_rot_scale = 0` (the head doesn't rotate, which would
misalign the eye/mouth layers) and `head_region = [x, y, w, h]` (what counts as "head" for pokes and where the speech
bubble anchors). Characters with a separate head layer, like Miu, can omit both.

The chest bounce uses `chest_region = [x, y, w, h]`: the image is drawn on a vertex grid and vertices inside an ellipse
oscillate with damping. The top edge stays still, so neck and shoulders don't move; place it just below the
collarbone.

### Video characters (Nami)

`nami_video/` holds 23 motion clips (WebP with alpha in `clips/<id>/NNNN.webp`, listed in `clips.json`). Every clip
starts and ends on the same "hub" pose, so any clip can follow any other seamlessly.

```bash
cargo run --release -- --preview out.png wave_hello 60   # render frame 60 of the wave clip
```

Clips are chosen by state (the `[video]` section of `character.toml`):

| When | Clip |
|---|---|
| Idle | `idle_breathe` looping; occasionally `look_around` / `head_tilt` / `stretch_yawn`; after 5 idle minutes `nod_off` |
| Waiting for the model / talking | `thinking` / `talk_gesture` looping |
| Launch / quit | `wave_hello` / `goodbye_wave` (quit waits for the wave to finish) |
| Poked on head, body, repeatedly | `head_tilt`, `surprised_flinch`, `shy_cheeks`; `angry_pout` |
| Emotion tags `[happy]` `[sad]`… | `happy_jump` / `clap` / `heart_hands`, `sad_droop`, `surprised_flinch`, `angry_pout`, `shy_cheeks` |
| Action tags `[wave]` `[bow]` `[nod]` `[shake]` `[tilt]` `[point]` `[clap]` `[jump]` `[heart]` `[spin]` `[peek]` `[stretch]` `[dance]` `[bye]` | matching clip |

When leaving a looping clip far from the hub pose, the app fast-forwards back to the hub along the shorter path
(~0.45 s, using each frame's `hub_dist`) before the next clip, so two different poses never ghost over each other.
One-shot clips always finish and later requests queue; emotion clips are skipped if something else is playing and have
a 20 s cooldown (`emotion_cooldown`). Video characters don't lip-sync (the clips have their own motion).

### Make your own character

Create `characters/<name>/` inside the config folder with a `character.toml` (see
`assets/characters/miu/character.toml`) and **SVG or PNG layers of the same canvas size**:

```
hair_back   body   head   blush
eyes_open   eyes_closed   eyes_happy  eyes_sad  eyes_angry  eyes_surprised   (eyes_shy…)
brows_neutral  brows_<emotion>
mouth_neutral  mouth_talk  mouth_<emotion>
```

Emotions: `neutral happy sad surprised angry shy`. Missing layers fall back to the neutral one.
Then set `character = "<name>"` in the config, or pick it from the menu.

Preview without opening a window:

```bash
cargo run --release -- --preview out.png happy        # or: ... neutral talk / neutral blink
cargo run --release -- --preview big.png neutral - 3  # last argument: zoom factor
```

## Configuration

All settings live in `config.toml` (template: [`config.example.toml`](config.example.toml)). Restart the app after
editing it by hand; the in-app menus (language, character, size, AI settings) save immediately.

| Key | Default | Meaning |
|---|---|---|
| `language` | `"vi"` | `vi`, `en` or `ja` |
| `character` | `"uma"` | Character folder name |
| `scale` | `0.55` | Avatar size (0.2–2.0) |
| `fps_idle` / `fps_active` | `30` / `60` | Frame rate when idle / when talking, poked or dragged |
| `always_on_top` | `true` | Keep the window above others |
| `hide_dock_icon` | `false` | macOS: hide the Dock icon (quit from the right-click menu) |
| `all_spaces` | `true` | macOS: show on every Space, including over full-screen apps |
| `bubble_seconds` | `6.0` | How long the speech bubble stays after the reply finishes |
| `speak_cps` | `28.0` | Text reveal / lip-sync speed (characters per second) |
| `[llm] provider` | `"anthropic"` | `anthropic`, `google` or `openai` (any OpenAI-compatible API) |
| `[llm] base_url`, `model` | Anthropic defaults | API endpoint and model |
| `[llm] api_key_env` / `api_key` | `ANTHROPIC_API_KEY` / `""` | Key from an environment variable, or stored in the file (the file wins) |
| `[llm] max_tokens`, `temperature`, `history_limit` | `400`, `0.8`, `20` | Reply length, randomness, messages of context |

## Performance

- **No WebView**: far less RAM than Electron/Tauri. A single binary with the default character embedded.
- **Rasterize once**: SVG/PNG layers become textures at the display's resolution (Retina-aware) at startup and on
  monitor changes; each frame is a handful of GPU texture draws.
- **Tight textures**: each layer keeps only its non-empty area.
- **Adaptive frame rate**: 30 fps idle, 60 fps when active (`fps_idle`, `fps_active`).
- **Low-power GPU** (`PowerPreference::LowPower`).
- **Synchronous HTTP on one thread** (ureq), no async runtime.
- Release build: LTO, `codegen-units = 1`, stripped.
- **Video characters** (measured on Apple Silicon, idle character: CPU 33–35% → about 15–23%):
  - WebP decoding through libwebp (`libwebp-sys`, NEON) straight into egui's premultiplied RGBA texture buffer.
  - Repaints are aligned to frame deadlines (24/s when idle); the decode thread sleeps until the next frame.
    Compressed bytes of recently played clips are cached in RAM (up to 32 MB). The hit-test mask samples 1/4 of pixels.
  - When the screen is locked/off or the window is covered, drawing and decoding stop (CPU drops to 0).
- **Runtime stats**: `WAIFU_STATS=1 cargo run --release` logs decoded frames/s, ms/frame, cache size, painted frames/s
  and `ui()` time every 10 seconds.

## Project layout

```
src/
  main.rs        transparent window setup, config loading, --preview mode
  app.rs         UI: avatar, speech bubble, chat box, menu, AI settings panel, click-through, frame pacing
  avatar.rs      animation: breathing, head sway, blinking, emotions, lip-sync, poke bounce
  character.rs   character loading, SVG/PNG rasterization to textures, hit-test mask
  video.rs       video characters: WebP decode thread, clip selection, cross-fades, per-frame mask
  llm.rs         streaming from Anthropic / OpenAI-compatible APIs (incl. Gemini); emotion and action tag parsing
  config.rs      config.toml loading and comment-preserving writes
  fonts.rs       system fonts with full Vietnamese diacritics and a Japanese fallback
  i18n.rs        vi / en / ja: UI strings, shared lines, reply-language rules
  platform/      macOS: NSWindow (click-through, all Spaces, Dock icon); Windows/Linux fallback
assets/characters/
  uma/           default character (PNG, embedded in the binary)
  miu/           SVG character
  nami_video/    video character (not in git)
```

## Development

```bash
cargo fmt
cargo clippy --all-targets
cargo test --release
cargo test --release -- --ignored --nocapture decode_speed   # video decode benchmark (needs nami_video)
```

Tests that need `nami_video` skip themselves when the folder is missing.

## Roadmap

- **Voice**: microphone + VAD → on-device Whisper (whisper.cpp/Metal) → LLM → TTS; lip-sync from audio amplitude.
- **Memory and screen awareness**: per-character user profile in SQLite; on-request screenshots via ScreenCaptureKit
  sent to a vision model.
- **Computer-use agent**: Accessibility API + CGEvent, showing each step, with a stop button and confirmation for
  sensitive actions.
- Live2D (Cubism Core via FFI) or 3D VRM (wgpu) for smoother animation than layer compositing.
- Click-through on Linux.

## Security

See [SECURITY.md](SECURITY.md) for how API keys are stored, what data leaves your machine, and how to report a
vulnerability.

## License

[MIT](LICENSE)

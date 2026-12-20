# Architecture

Vyra is a multi-crate Rust workspace paired with a lightweight Tauri v2 frontend (zero heavy JS framework dependencies).

## Workspace Crates

| Crate | Responsibility |
| :--- | :--- |
| **`vyra-core`** | Shared domain logic: `settings`, `machine` (cross-platform PC/dock/app discovery), `memory` (persistent local memory + secret guard), `desktop` (0-token window fast-path + Stage 1 safe prefix extractor), `launch` (fuzzy app/URL/URI launcher), `media` (MPRIS/PipeWire/macOS/Windows media & per-app volume), `sysops` (safe OS control), `confirm` (pending-confirmation store for power actions), `autostart` (Linux/macOS/Windows boot registration), `cursor_fx` (loopback UDP telemetry + yield stamp), `guard` (cross-process single-writer `runtime.lock` + repeat guard), `focus`, `history`, `ipc`, `langs` (100 languages), `clients`. |
| **`vyra-audio`** | `cpal` live microphone capture, phase-continuous **Lanczos-3** sinc resampler (`48 kHz → 16 kHz`), 85 Hz high-pass filter, adaptive noise-floor energy VAD. |
| **`vyra-stt`** | Local `whisper.cpp` inference (`gpu` Vulkan/Metal or CPU), Silero VAD speech gate (`ggml-silero-v5.1.2.bin`), dynamic context vocabulary prompting, hallucination & loop filter. |
| **`vyra-body`** | Cross-platform OS control `Body` trait (`linux.rs` uinput/xkbcommon/AT-SPI/evdev, `macos.rs` CoreGraphics/JXA/System Events/CGEventTap, `windows.rs` Win32/UIAutomation/WH_MOUSE_LL), shared `shot.rs` (high-DPI ruler + zoom crop + JPEG encoder), shared cubic ease-out `glide_points`. |
| **`vyra-bridge`** | AI backend connectors: persistent Claude Code `stream-json` (`claude.rs`) and ACP (in `lib.rs`; only one-shot `allow_once`/`reject_once` permission options are ever selected) for Antigravity, opencode, Gemini CLI, Goose, and Qwen. |
| **`vyra-setup`** | Model catalog with SHA-256 verification, resumable HTTP downloads, and safe client configuration helpers. |
| **`vyra-mcp`** | Stdio MCP server exposing 22 serialized desktop tools (`monitors`, `windows`, `focus_window`, `window_action`, `clipboard`, `snapshot`, `screenshot`, `click`, `hover`, `drag`, `type_text`, `key`, `scroll`, `open`, `media`, `system`, `memory`, `wait`, `code`, `projects`, `consult`, `listen`) serialized by an in-process `action_lock` plus a cross-process `runtime.lock` (only one Vyra client drives the desktop at a time), protected by repeat, coordinate, app and key safety guards. Also a small CLI: `doctor`, `connect`/`disconnect` (`connect.rs`) and `--dry-run`. |
| **`vyra-app`** | Tauri v2 desktop application hosting the onboarding wizard (`index.html`), settings (`settings.html`), Dynamic Island glass pill (`pill.html`), 60 fps click-through cursor overlay (`overlay.html`), voice pipeline (`voice.rs`), KWin Wayland compositor helper (`kwin.rs` + `blur.rs`), pill input region (`input_region.rs`, so the transparent window never swallows clicks), shutdown/reboot confirmation card (`confirm_card.rs`), client setup wizard commands (`wizard.rs`), memory/history commands (`memory_cmds.rs`), and system tray. |

## Data Flow

```text
Microphone ─▶ vyra-audio (Lanczos-3 + 85Hz HPF + Energy VAD)
           ─▶ vyra-stt (Silero VAD + Whisper GPU/CPU + dynamic machine vocab)
           ─▶ vyra-app/voice.rs (wake phrase / follow-up / Stage-1 0-token pre-exec)
           ─▶ vyra-app/main.rs (local fast-path OR smart-routed AI turn via vyra-bridge)
           ─▶ vyra-mcp ─▶ vyra-body (OS APIs / AT-SPI / cubic glide + UDP cursor_fx)
                                           │
                                           ▼
                         vyra-app overlay (60 fps Canvas trail + "Vyra" badge)
                         vyra-body watch_user_mouse ──▶ instant yield on physical touch
```

## Local Data Directory

All user-specific data stays strictly outside the repository (`~/.local/share/vyra/` on Linux, `~/Library/Application Support/vyra/` on macOS, `%LOCALAPPDATA%\vyra\` on Windows):

- `settings.json` — user preferences (atomic writes)
- `memory.json` — learned facts, aliases, and STT vocabulary (`0600`)
- `history.jsonl` — local command/reply log
- `models/` — downloaded Whisper & Silero VAD models
- `workspace/` — isolated empty working directory for AI sessions (keeps the agent away from your personal files unless explicitly requested)

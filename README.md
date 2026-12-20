<p align="center">
  <img src="docs/assets/logo.png" alt="Vyra Logo" width="112" height="112" />
</p>

<h1 align="center">Vyra</h1>

<p align="center">
  <strong>Open-source voice desktop assistant for Linux, macOS, and Windows.</strong><br/>
  Operate your apps by voice with local speech recognition and your own AI subscription or local model.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-Workspace-orange?logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/Platforms-Linux%20%7C%20macOS%20%7C%20Windows-6366f1" alt="Platforms" />
  <img src="https://img.shields.io/badge/STT-Local%20Whisper-34d399" alt="Local Whisper" />
  <img src="https://img.shields.io/badge/License-Apache--2.0-blue" alt="Apache-2.0" />
</p>

<p align="center">
  <a href="docs/INSTALL.md">Installation</a> ·
  <a href="docs/FEATURES.md">Features</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="docs/PERMISSIONS.md">Permissions &amp; Privacy</a> ·
  <a href="docs/ROADMAP.md">Roadmap</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="docs/CONTRIBUTING.md">Contributing</a>
</p>

## What Vyra does

Most voice desktop agents lock you into one operating system and one paid cloud tier, and they stream your microphone off your computer. Vyra runs speech recognition locally and connects to the AI tool you already use.

- **Automatic setup on any machine:** On first launch, Vyra detects your OS, desktop environment, default browser, pinned Dock or Taskbar apps, installed applications, and monitors. Those app names are fed straight into local Whisper so it recognizes your tools right away.
- **One-click AI setup for everyone:** Install and connect Google Antigravity (free with a personal Google account), Gemini CLI (free Google account), Claude Code, opencode (free and offline with Ollama), Qwen Code, or Goose directly inside the app on Linux, macOS, and Windows.
- **Start acting while you speak:** Safe leading actions such as opening apps, focusing or moving windows, and pausing media run locally in about 15 ms with zero LLM tokens while you finish speaking. Remaining multi-step actions continue in one AI turn without repeating finished steps.
- **Smooth live cursor and instant handoff:** Watch Vyra glide to targets with a tapered cursor ribbon, click ring, and floating Vyra tag across three speed modes (Fast, Balanced, Deliberate). Touch your physical mouse or press Esc twice to take control back in under 16 ms.
- **Low token usage:** Vyra prioritizes OS APIs, keyboard shortcuts, and semantic accessibility trees before taking screenshots, caps persistent memory at 480 characters, and runs simple tasks on your light model while escalating complex multi-step tasks for a single turn.
- **Local speech recognition in 100 languages:** Runs `whisper.cpp` (Vulkan GPU or CPU) with Silero VAD and Lanczos-3 resampling. Audio stays on your computer.
- **Dark and light themes, English and Turkish UI, autostart:** Switch between dark and light mode, 6 accent colors, and English or Turkish live across every window. Built-in autostart works on Linux (`systemd` / XDG), macOS (`LaunchAgent`), and Windows (`HKCU Run`).

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/wizard-welcome.png" alt="Vyra Onboarding" /><br/>
      <sub><b>Onboarding wizard (Dark and Light themes, EN / TR)</b></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/wizard-ready.png" alt="Ready & Autostart Setup" /><br/>
      <sub><b>Automatic PC detection, autostart, and live cursor setup</b></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/settings-screen.png" alt="Multi-Monitor & Theme Settings" /><br/>
      <sub><b>Multi-monitor map, speed modes, dark/light theme, and accent colors</b></sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/cursor-overlay.png" alt="Live Cursor Trail & Vyra Badge" /><br/>
      <sub><b>Click-through tapered cursor ribbon, click ring, and Vyra tag</b></sub>
    </td>
  </tr>
</table>

## Platform support

| Platform | Window & Input Control | Accessibility Tree | Screen Capture | Live Cursor & Touch Handoff | Autostart on Login |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Linux** (KDE Wayland, GNOME, X11) | `uinput` + `xkbcommon` + KWin | AT-SPI2 (modal/toolbar/close aware) | KWin / Spectacle + ruler | Native GTK3 Cairo + Wayland empty input region + `evdev` mouse watch | `systemd --user` / XDG `.desktop` |
| **macOS** (14+ Apple Silicon & Intel) | CoreGraphics / JXA (`CGEvent`) | System Events AX tree | `screencapture` + ruler | Click-through overlay + `CGEventTap` physical watch | `~/Library/LaunchAgents` plist |
| **Windows** (10 22H2 / 11 x64) | Win32 `user32.dll` (`SetCursorPos` / `mouse_event`) | UI Automation (`UIAutomationClient`) | `.NET CopyFromScreen` + ruler | Click-through overlay + `WH_MOUSE_LL` (`LLMHF_INJECTED`) | `HKCU\...\Run` registry entry |

Linux (Arch Linux, KDE Plasma 6 Wayland, multi-monitor, NVIDIA Vulkan GPU) is verified end-to-end on real hardware. macOS (Apple Silicon and Intel) and Windows x64 binaries are built and packaged via GitHub Actions CI.

## Quick start

### Prebuilt downloads (Linux, macOS, Windows)
Download the package for your OS from **[GitHub Releases](https://github.com/sleax-dev/vyra/releases)**, extract it, and run `vyra-app` (`vyra-app.exe` on Windows).

### Build from source on Linux (Arch / Ubuntu / Fedora)
```bash
git clone https://github.com/sleax-dev/vyra.git
cd vyra
./scripts/install-local.sh
```
This builds release binaries (enabling Vulkan GPU acceleration for Whisper when Vulkan headers and `glslc` are available) and installs the icon, desktop launcher, and binaries into `~/.local/share/vyra/bin/`.

### Build from source on macOS & Windows
Requires Rust 1.94+ (the MSRV CI checks):
```bash
git clone https://github.com/sleax-dev/vyra.git
cd vyra
cargo build --release -p vyra-app -p vyra-mcp
```
See **[docs/INSTALL.md](docs/INSTALL.md)** for full OS dependencies and permissions.

## Use Vyra's tools from your own AI client

`vyra-mcp` is a standard stdio MCP server, so it also works without the app:

```bash
vyra-mcp connect --list              # gemini, qwen, opencode, cursor, claude
vyra-mcp connect gemini              # shows what it would change
vyra-mcp connect gemini --yes        # backs up the config, adds only the `vyra` entry
vyra-mcp disconnect gemini --yes     # removes only the `vyra` entry
vyra-mcp doctor                      # readiness check (uinput, input group, AT-SPI, ...)
vyra-mcp --dry-run                   # server mode where nothing is executed: try a new client safely
```

## Documentation

| Document | Description |
| :--- | :--- |
| **[docs/INSTALL.md](docs/INSTALL.md)** | Installation and dependencies for Linux, macOS, and Windows |
| **[docs/FEATURES.md](docs/FEATURES.md)** | Pre-execution, automatic PC detection, memory, live cursor FX, and model routing |
| **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)** | Workspace crate layout, MCP tools, IPC channels, and data flow |
| **[docs/PERMISSIONS.md](docs/PERMISSIONS.md)** | Required OS permissions, safety checks, and local-first privacy |
| **[docs/ROADMAP.md](docs/ROADMAP.md)** | Current status, platform testing matrix, and next milestones |
| **[CHANGELOG.md](CHANGELOG.md)** | Version history and release notes |
| **[SECURITY.md](SECURITY.md)** | Security model and vulnerability reporting |
| **[docs/CONTRIBUTING.md](docs/CONTRIBUTING.md)** | Development commands, testing, and contribution guidelines |

## License

Licensed under the [Apache License 2.0](LICENSE).

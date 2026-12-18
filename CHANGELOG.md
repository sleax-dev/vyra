# Changelog

All notable changes to **Vyra** are documented in this file.

## [0.1.0] — 2026-12-18

### Added
- **Local Voice Pipeline:** `cpal` capture, phase-continuous Lanczos-3 resampler (`48 kHz → 16 kHz`), 85 Hz HPF, adaptive energy VAD, Silero VAD speech gate, and GPU/CPU `whisper.cpp` supporting 100 languages with custom wake phrases and sliding follow-up window.
- **Two-Stage Start While Speaking:** Local zero-token prefix pre-execution (~15 ms) for safe reversible actions while speaking, paired with `[Vyra already did: ...]` continuity handoff into a single AI turn.
- **Zero-Setup Auto PC Discovery:** Automatic local profiling of OS, desktop environment, default browser, Dock/Taskbar apps (KDE Plasma, `kdockwrc`, GNOME Shell, macOS Dock, Windows Start/Taskbar), installed apps, and dynamic Whisper vocabulary.
- **Persistent Local Memory:** Local `memory.json` (`0600`) with secret/password guard, MCP `memory` tool, and Settings UI editor.
- **Live 60 fps Cursor FX & Touch-to-Yield:** Smooth cubic ease-out cursor glide (including accessibility clicks), click-through 60 fps glowing comet trail, double click ripple, floating `Vyra` cursor badge, and hardware-distinguished physical mouse touch yield (`evdev` on Linux, `CGEventTap` on macOS, `WH_MOUSE_LL` on Windows).
- **Cross-Platform Autostart on Login:** Linux (`systemd --user` / XDG `.desktop`), macOS (`LaunchAgent`), and Windows (`HKCU\...\Run`), configurable during onboarding and in Settings.
- **Redesigned UI, Logo & 6 Live Accent Themes:** New interlocking geometric V logo, aurora onboarding wizard, visual multi-monitor map, Dynamic Island glass pill, and 6 live-synced accent palettes (Indigo, Violet, Cyan, Rose, Amber, Emerald).
- **Semantic Accessibility & Safety Guards:** Modal/sidebar/window-close tagging (`dialog>`, `toolbar-toggle`, `window-close-button`), viewport filtering, MPRIS multi-tab metadata guard, dead-zone/pill/app pre-click guards, dangerous shortcut blocklist, and `confirmed=true` power gate.
- **Limit & Token Efficiency:** ~5,200-token baseline (3.1× reduction), compact schemas, compressed JPEG screenshots with coordinate rulers & 1:1 zoom crop, 14-turn/15-min idle context rotation, and single-turn medium-tier auto-elevation for complex multi-step GUI tasks.
- **Multi-OS CI Release Workflow:** GitHub Actions build pipeline for Linux x64, macOS arm64/x64, and Windows x64.

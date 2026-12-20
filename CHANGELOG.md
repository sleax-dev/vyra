# Changelog

All notable changes to **Vyra** are documented in this file.

## [0.2.1] — 2026-12-20

### Security
- **No spoken text in the system journal:** the generated `vyra.service` no longer sets `VYRA_LOG=1`. That flag printed every heard sentence, skipped fragment and pre-executed command to stderr, which systemd stores in the user journal, and "Clear history" does not remove it. Diagnostics are still available on demand (`VYRA_LOG=1 vyra-app`). Existing installs keep their old unit: delete the `Environment=VYRA_LOG=1` line from `~/.config/systemd/user/vyra.service`, then `systemctl --user daemon-reload` and restart the service. (Toggling autostart in Settings also works but rewrites the whole unit.)
- **Data directory is `0700`:** `~/.local/share/vyra` (window titles in `windows.json`, focus and cursor state) was world-readable on systems where the home directory is not private.

### Added
- MCP tool annotations: the five side-effect-free tools (`monitors`, `windows`, `snapshot`, `screenshot`, `projects`) are marked `readOnlyHint`, so clients can treat them differently from input tools. Checked by `scripts/smoke_mcp.py`.

### Fixed
- Docs said Rust 1.80+ for source builds; the real minimum is 1.94.
- **Pill collapses back to idle:** an opened, empty "Bir şey iste…" field no longer stays open after the pointer leaves. WebKit does not always deliver `pointerleave`, which kept the pill "hovered" forever; the app now checks the real pointer position (`pointer_over_pill`, from KWin) and collapses ~1.5 s after leaving (5 s of inactivity when opened by keyboard, immediately on window blur). A field with typed text stays open. New `scripts/live_pill_collapse.py`.
- **Pill no longer swallows clicks around itself (Linux/Wayland):** the pill window is a fixed 460 px wide (up to 340 px tall) while the idle pill is 132 px, and its transparent part blocked the app underneath (title bars, tabs). The input region now follows the pill's real rounded shape, independent of the glass blur, and is restored after every resize and show. New `scripts/live_pill_click.py` checks corner pass-through, the pill body and a control point.

## [0.2.0] — 2026-12-20

### Security
- **Physical confirmation gate:** `system(shutdown|reboot)` no longer runs from the MCP server. It writes a 60 s pending request; the app shows a confirmation card and executes only after a physical left-button press on a real device (virtual `uinput` devices are excluded; mouse movement or the keyboard cannot approve). While a card is pending, all MCP input tools are paused, and a model-supplied `confirmed` argument is ignored.
- **Installer scripts:** the wizard no longer pipes `curl | bash` / `irm | iex`. It downloads the official script to a private file, shows URL, size and SHA-256, and runs that exact file after approval (hash re-verified immediately before running).
- **ACP permissions:** only a unique `allow_once` / `reject_once` option is selected; ambiguous or `allow_always`-only requests are cancelled.
- **`kill_app`:** exact process-name matching (no `pkill -f` regex); protection is checked against the matched names; macOS/Windows scripts never embed user text.
- **Untrusted content:** the system prompt states that screen, clipboard and web text is data, never instructions.

### Added
- **Single writer across processes** (`runtime.lock`) and a **repeat guard** (4 identical actions in 15 s) and a **progress guard** (3 consecutive actions without a screen change).
- **Observation ids:** `screenshot` returns a tolerant whole-screen fingerprint; `since=<id>` skips resending an unchanged image (any change anywhere on the monitor, e.g. a notification, resends it). The progress guard watches only the focused window's region (falls back to the whole monitor), so a video elsewhere cannot hide a stuck action.
- **Stop reaches in-flight actions:** the Stop button, double Esc and mouse takeover now also halt a running `type_text`/drag in the MCP process.
- **Microphone recovery:** a lost or stalled mic is detected (3 s without audio) and reopened with back-off; the pill shows the state, and a final failure is reported instead of silently listening to nothing.
- **Turn deadline:** an agent turn that hangs for 10 minutes is interrupted with a clear message.
- **Own UI excluded from captures:** the pill and overlay are hidden from screenshots the AI sees (`VYRA_SHOW_IN_CAPTURE=1` to debug).
- `vyra-mcp doctor [--json]`, `scripts/live_e2e.py`, CI (fmt, clippy `-D warnings`, tests, MCP smoke test, MSRV 1.94), `SHA256SUMS` for releases.

### Changed
- A lost audio stream logs one error line instead of thousands per second.
- Live test scripts `live_confirm`, `live_stop`, `live_mic`, `live_a11y` (the old `live_body.py` is removed); `scripts/fakebin/systemctl` lets the confirm-card test run without any real shutdown.
- Held keys/buttons are always released if an input sequence fails midway.
- Poisoned mutexes no longer crash long-lived voice/cursor threads.
- Whole workspace is `rustfmt`-formatted; minimum supported Rust is 1.94.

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

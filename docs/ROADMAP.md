# Roadmap

## Released — `v0.2.0`

- Physical-click approval for shutdown/reboot, hash-confirmed installer scripts, single-writer lock, repeat/progress guards, Stop that interrupts in-flight typing, microphone auto-recovery, pill hidden from AI screenshots, `vyra-mcp doctor` (see CHANGELOG)

## Released — `v0.1.0`

- Local speech recognition via `whisper.cpp` (Vulkan GPU + CPU) + Silero VAD + phase-continuous Lanczos-3 resampling (100 languages)
- Two-stage **Start While Speaking** zero-token local pre-execution + single-turn continuity handoff
- Automatic cross-platform PC, browser, Dock/Taskbar (KDE, GNOME, macOS, Windows), app, and monitor discovery
- Persistent local memory with secret filtering (`0600`, `≤480` char prompt cap) & dynamic local Whisper vocabulary
- Semantic AT-SPI accessibility (`dialog>`, `toolbar-toggle`, `window-close-button`, viewport filtering) + pre-click/pre-type hardware guards
- 3.1× token reduction (~5,200-token baseline), smart single-turn medium-tier routing, automatic session rotation
- Live 60 fps click-through cursor FX (comet trail, click ripple, floating `Vyra` badge) + hardware-distinguished touch-to-yield (Linux/macOS/Windows)
- Redesigned onboarding wizard, interlocking geometric V logo, 6 live accent themes, and cross-platform autostart on login
- 22 serialized MCP desktop tools (`vyra-mcp`) + Dynamic Island glass pill + multi-monitor visual map

## Next Milestones (`v0.3`)

- [ ] Keep splitting `crates/vyra-app/src/main.rs` (wizard and memory commands are out; tray, overlay/FX and `dispatch_voice` remain), pure moves only

- [ ] Native macOS & Windows hardware verification and signed installer packages (`.dmg` / `.msi`)
- [ ] Built-in acoustic echo cancellation (PipeWire `libspa-aec-webrtc` on Linux; native AEC on macOS/Windows) for speaker playback during always-listen mode
- [ ] Native macOS hardware notch geometry detection (`NSScreen.safeAreaInsets` + `auxiliaryTopLeftArea`) and Windows Acrylic / macOS vibrancy glass surfaces
- [ ] Full end-to-end verification across additional ACP backends (`opencode` + Ollama, Gemini CLI, Goose, Qwen)
- [ ] Optional on-screen visual annotation layer (arrows/highlights for guided walkthroughs)
- [ ] Multilingual UI localization (English, Turkish, German, French, Spanish, Japanese)

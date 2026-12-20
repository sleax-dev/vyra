# Roadmap

## Released — `v0.2.1`

- Pill no longer swallows clicks around itself and collapses back to idle (Linux), spoken text no longer reaches the system journal, `0700` data directory, `readOnlyHint` on side-effect-free MCP tools (see CHANGELOG)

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

- [ ] **Code-level gate for destructive actions** (today only `shutdown`/`reboot` are enforced in code; the rest relies on the system prompt). Scope follows the owner's rule: gate permanent deletion (Shift+Delete, `rm`/`shred`/`del` typed into a terminal, "delete permanently" labels), payments/purchases and sudo/password prompts; do **not** gate sending messages or Enter. Needs the confirmation card generalized: the pending request must carry the action and the MCP call must block, then resume or fail after the decision
- [ ] `vyra-mcp` unit tests for the safety guards: key blocklist, coordinate bounds, input blocked while a confirmation is pending, repeat-guard key, read-only tool set
- [ ] Replace the unmaintained `zbus` family (`zbus_names`, `zvariant*`, RUSTSEC-2026-0370/0371/0372) and `chrono` (RUSTSEC-2026-0543); `cargo audit` reports no vulnerabilities today
- [ ] `dry_run` / `guide` execution modes and a `connect` / `disconnect` command
- [ ] Hand-test of the approval card with a real physical click (cannot be automated), then macOS/Windows hardware checks

- [ ] Keep splitting `crates/vyra-app/src/main.rs` (wizard and memory commands are out; tray, overlay/FX and `dispatch_voice` remain), pure moves only

- [ ] Native macOS & Windows hardware verification and signed installer packages (`.dmg` / `.msi`)
- [ ] Built-in acoustic echo cancellation (PipeWire `libspa-aec-webrtc` on Linux; native AEC on macOS/Windows) for speaker playback during always-listen mode
- [ ] Native macOS hardware notch geometry detection (`NSScreen.safeAreaInsets` + `auxiliaryTopLeftArea`) and Windows Acrylic / macOS vibrancy glass surfaces
- [ ] Full end-to-end verification across additional ACP backends (`opencode` + Ollama, Gemini CLI, Goose, Qwen)
- [ ] Optional on-screen visual annotation layer (arrows/highlights for guided walkthroughs)
- [ ] Multilingual UI localization (English, Turkish, German, French, Spanish, Japanese)

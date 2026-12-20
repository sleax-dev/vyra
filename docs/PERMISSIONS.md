# Permissions & Privacy

Vyra is designed around strict **local-first privacy** and **least-privilege safety**.

## Privacy Guarantees

- **100% Local Speech Recognition:** Microphone audio is processed in RAM by `whisper.cpp` + Silero VAD. Raw audio is never saved to disk and never sent to any external server.
- **No Persistent Screenshots:** Screen captures are taken only when the AI explicitly needs visual inspection; temporary image files are deleted immediately after encoding.
- **No Telemetry or Analytics:** Vyra makes zero background network calls other than downloading your chosen Whisper model (verified by SHA-256) and passing your text commands to the AI client you selected.
- **Secret Protection in Memory:** `memory.rs` automatically rejects passwords, API keys, tokens, PINs, and private keys from being stored in `memory.json` (`0600`).
- **Isolated Agent Workspace:** The AI CLI launches inside `<data_dir>/workspace` (an empty directory) with built-in shell/file-edit tools disabled (`--tools ""` in Claude Code; permission denials in ACP), restricting it strictly to Vyra's guarded MCP tools.

## Safety Gates

- **Everyday actions** (opening apps, media controls, window management, typing requested messages) run without annoying confirmation prompts.
- **Critical / destructive system actions** (`shutdown`, `reboot`, admin/`sudo`, passwords, payments, permanent deletion) require explicit user confirmation (`system(shutdown|reboot)` only writes a pending request; the app shows a confirmation card and runs the action only after a physical click on it. The model has no way to confirm, and the MCP input tools are paused while a card is pending).
- **Protected processes:** `system(kill_app)` matches exact process names only and refuses to terminate critical OS/compositor processes (`systemd`, `kwin`, `pipewire`, `explorer.exe`, `WindowServer`, etc.) or Vyra itself.
- **Hardware input guards:** `vyra-mcp` blocks dangerous system shortcuts (`Ctrl+Alt+Del`, `Super+L`, `Ctrl+Alt+F1..12`), dead-zone coordinates, self-clicks on Vyra's pill, and mismatched-app clicks/typing.
- **Emergency stop anytime:** Touch your physical mouse while Vyra is acting, press `Esc` twice within 800 ms, press `Ctrl+Shift+Esc` (KDE), or click **Stop** on the pill.

## Required OS Permissions

| OS | Permission | Purpose |
| :--- | :--- | :--- |
| **Linux** | `input` group (`/dev/uinput`, `/dev/input/event*`) | Virtual mouse/keyboard + passive physical mouse touch yield & `Esc+Esc` stop |
| **Linux** | Accessibility (`org.a11y.Status`) | Reading UI element trees for 0-pixel clicks |
| **Linux** | Microphone (PipeWire / PulseAudio) | Local Whisper speech recognition |
| **macOS** | Microphone | Local Whisper speech recognition |
| **macOS** | Accessibility | Cursor glide, clicking, shortcuts, AX tree, and `CGEventTap` touch yield |
| **macOS** | Screen Recording | Visual screenshots when needed |
| **Windows** | Microphone | Local Whisper speech recognition |
| **Windows** | Standard user session (no admin required) | Win32 input, UI Automation, `WH_MOUSE_LL` touch yield, `HKCU` autostart |

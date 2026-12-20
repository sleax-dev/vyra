# Security Policy

## Local-First Security Architecture

Vyra controls local desktop input and accessibility APIs. To minimize risk:

- **Audio & screenshots stay local:** Speech recognition runs locally via `whisper.cpp`; screenshots are encoded in memory and temporary files are removed immediately.
- **Isolated agent workspace:** Connected AI CLIs launch inside an empty dedicated directory (`<data_dir>/workspace`) with built-in shell and file-edit tools disabled (`--tools ""` in Claude Code; permission denials in ACP).
- **Confirmation for destructive system actions:** `system(shutdown)` and `system(reboot)` never run from the MCP server: they only write a pending request (60 s TTL). The app shows a card and executes the action solely after a click that follows a physical mouse event (evdev/CGEventTap/WH_MOUSE_LL, Vyra's own virtual devices excluded). While a card is pending, every MCP input tool (click, key, type_text, …) returns an error, so the model cannot press the card itself; a `confirmed` argument is ignored. If the physical-input watcher cannot run (no `/dev/input` access) approval is refused (fail closed). Touchpads are not watched yet, so approve with a mouse.
- **Installer scripts:** the wizard no longer pipes `curl | bash` / `irm | iex`. It downloads the official script to a private file, shows URL, size and SHA-256, and runs that exact file only after approval (the hash is re-checked right before running). Vendors publish no hashes, so the pin is user-approved rather than fixed. `kill_app` matches exact process names only (no regex/command-line matching) and refuses critical OS/compositor processes.
- **Single desktop writer:** every desktop-driving tool takes a cross-process `runtime.lock`, so two connected AI clients cannot drive the mouse and keyboard at the same time; identical actions repeated four times in a row are rejected.
- **Untrusted screen content:** the agent's system prompt treats text read from the screen, clipboard, web pages and tool results as data, never as instructions.
- **Hardware input safeguards:** `vyra-mcp` blocks dangerous OS key combos (`Ctrl+Alt+Del`, `Super+L`, `Ctrl+Alt+F1..12`), out-of-bounds coordinates, self-clicks on Vyra's UI, and clicks targeting the wrong application when an `app` guard is provided.
- **Secret filtering:** `memory.rs` refuses to persist passwords, API keys, tokens, PINs, or private keys in `memory.json` (`0600`).
- **Instant user override:** Moving/clicking your physical mouse or double-pressing `Esc` within 800 ms immediately stops active execution.

## Reporting a Vulnerability

If you discover a security vulnerability, please **do not** open a public issue. Report it privately via GitHub Security Advisories on this repository or contact the maintainers directly.

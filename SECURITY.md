# Security Policy

## Local-First Security Architecture

Vyra controls local desktop input and accessibility APIs. To minimize risk:

- **Audio & screenshots stay local:** Speech recognition runs locally via `whisper.cpp`; screenshots are encoded in memory and temporary files are removed immediately.
- **Isolated agent workspace:** Connected AI CLIs launch inside an empty dedicated directory (`<data_dir>/workspace`) with built-in shell and file-edit tools disabled (`--tools ""` in Claude Code; permission denials in ACP).
- **Explicit confirmation for destructive system actions:** `system(shutdown)` and `system(reboot)` enforce `confirmed=true` at the MCP tool boundary. Critical OS/compositor processes cannot be terminated via `kill_app`.
- **Hardware input safeguards:** `vyra-mcp` blocks dangerous OS key combos (`Ctrl+Alt+Del`, `Super+L`, `Ctrl+Alt+F1..12`), out-of-bounds coordinates, self-clicks on Vyra's UI, and clicks targeting the wrong application when an `app` guard is provided.
- **Secret filtering:** `memory.rs` refuses to persist passwords, API keys, tokens, PINs, or private keys in `memory.json` (`0600`).
- **Instant user override:** Moving/clicking your physical mouse or double-pressing `Esc` within 800 ms immediately stops active execution.

## Reporting a Vulnerability

If you discover a security vulnerability, please **do not** open a public issue. Report it privately via GitHub Security Advisories on this repository or contact the maintainers directly.

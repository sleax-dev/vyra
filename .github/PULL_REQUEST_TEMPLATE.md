## What and why

## Checks
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`
- [ ] `python3 scripts/smoke_mcp.py` (if MCP tools changed)
- [ ] Linux-only code is behind `cfg`; macOS/Windows paths still compile
- [ ] Docs / CHANGELOG updated; no personal data, paths or monitor IDs committed

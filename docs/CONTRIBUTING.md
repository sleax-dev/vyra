# Contributing to Vyra

Contributions, bug reports, and platform tests (especially native macOS and Windows verification) are welcome!

## Development Commands

```bash
# Run the full workspace test suite
cargo test --workspace

# Run Clippy with warnings as errors
cargo clippy --workspace --all-targets -- -D warnings

# Verify frontend JavaScript syntax
node --check crates/vyra-app/ui/theme.js
node --check crates/vyra-app/ui/app.js
node --check crates/vyra-app/ui/overlay.js
node --check crates/vyra-app/ui/pill.js
node --check crates/vyra-app/ui/settings.js

# MSRV check (Rust 1.94) and format check, as CI runs them
cargo +1.94 check --workspace --locked
cargo fmt --all --check

# MCP smoke test, `vyra-mcp doctor`, and live desktop tests (they touch the screen; read the script header first)
python3 scripts/smoke_mcp.py
python3 scripts/live_e2e.py

# Build & install release locally (Linux, auto-enables Vulkan GPU if available)
./scripts/install-local.sh
```

> **No `libclang` installed?** Builds fail inside `whisper-rs-sys` (bindgen). Set `WHISPER_DONT_GENERATE_BINDINGS=1` to use the bundled bindings; `scripts/install-local.sh` does this automatically when libclang is missing.

## Dependencies

There is no Dependabot. Updating is manual: `cargo update` (then the full check list above), `cargo audit` for security advisories (the `Security audit` workflow runs it weekly and when `Cargo.lock` changes), and `python3 scripts/gen_third_party.py` to regenerate `THIRD_PARTY_LICENSES.md` whenever dependencies change. Never bump `dtolnay/rust-toolchain@1.94` in the workflows: that tag *is* the MSRV.

## Guidelines

- **Stay client-agnostic and cross-platform:** Guard OS-specific dependencies under `[target.'cfg(...)'.dependencies]` in `Cargo.toml` and provide clean implementations across Linux, macOS, and Windows.
- **Respect user limits:** Keep system prompts, tool schemas, and context headers concise; prefer 0-token local paths and headless OS APIs over screenshots.
- **Keep personal data out of the repo:** Never hardcode personal names, machine-specific paths, monitor IDs, or private configs in source code or tests.
- **Test before submitting:** Ensure `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly.

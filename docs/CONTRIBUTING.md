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

# Build & install release locally (Linux, auto-enables Vulkan GPU if available)
./scripts/install-local.sh
```

## Guidelines

- **Stay client-agnostic and cross-platform:** Guard OS-specific dependencies under `[target.'cfg(...)'.dependencies]` in `Cargo.toml` and provide clean implementations across Linux, macOS, and Windows.
- **Respect user limits:** Keep system prompts, tool schemas, and context headers concise; prefer 0-token local paths and headless OS APIs over screenshots.
- **Keep personal data out of the repo:** Never hardcode personal names, machine-specific paths, monitor IDs, or private configs in source code or tests.
- **Test before submitting:** Ensure `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass cleanly.

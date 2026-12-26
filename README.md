# AI Instruction Checker

[![CI](https://github.com/agentic-vibes/ai-instruction-checker/actions/workflows/ci.yml/badge.svg)](https://github.com/agentic-vibes/ai-instruction-checker/actions/workflows/ci.yml)

Inspect which project instructions Codex or Claude Code would load and check their agent definitions. The Rust CLI and library work offline and leave the scanned project unchanged.

## Requirements

Building from source requires a current stable Rust toolchain with Cargo.

## Installation

Download a binary and its matching `.sha256` file from [GitHub Releases](https://github.com/agentic-vibes/ai-instruction-checker/releases). Verify the SHA-256 digest before running it. On macOS and Linux, make the binary executable and place it on your PATH as `ai-instruction-checker`. On Windows use `ai-instruction-checker.exe`.

To install from this checkout, use Cargo.

```sh
cargo install --locked --path .
```

Cargo needs the dependencies cached for an offline build. The scanner itself needs no network access.

## Updating

```sh
ai-instruction-checker update --check
ai-instruction-checker update
```

Only these commands contact GitHub. `--check` reads release metadata without
changing files. `update` downloads a newer stable release for this platform,
checks SHA-256 and replaces the running executable for its next invocation.
The installation directory must be writable. Both commands exit 0 on success
(including when already current) and 2 on failure. For package-managed installs,
use your package manager. Older binaries without `update` need a one-time
manual upgrade to a build that supports it.

## Configuration

Run from the project root or pass `--root`. The checker reads a TOML file only when you pass `--config`. See the [configuration guide](docs/usage.md) for aliases and limits.

## Quick start

```sh
ai-instruction-checker check . --profile all --format json
ai-instruction-checker check . --coverage --format json
ai-instruction-checker explain --profile codex --root . --cwd src --path src/main.rs
ai-instruction-checker explain --profile claude-code --root . --cwd . --path src/main.rs
ai-instruction-checker agents list --profile all
ai-instruction-checker agents check --profile claude-code
ai-instruction-checker rules list
ai-instruction-checker rules explain CODEX_SHADOWED
```

The Codex example models a session in an existing `src` directory. Change `--cwd` to `.` to compare the startup chain while keeping the same target. Add `--estimate-tokens` for a rough estimate of included text.

## Documentation

The [rule catalog](docs/rules.md) lists the evidence for each finding and the client versions checked. See the [report schema](schemas/report.json) for the JSON structure. For Rust integrations, use [scan and Options](src/lib.rs).

## Testing

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
cargo run --locked --release --example package
```

The last command copies the native binary to `target/dist` and writes its SHA-256 checksum.

## Changelog

See the [changelog](CHANGELOG.md) for release history.

## License

[MIT](LICENSE)

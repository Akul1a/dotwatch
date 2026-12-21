# Contributing to dotwatch

Thanks for taking the time to contribute! This document explains how to build, test and
submit changes.

## Prerequisites

- **Rust** 1.74 or newer (stable). Install via [rustup](https://rustup.rs/).
- A C toolchain (`gcc`/`clang`) — `rusqlite` is built with the bundled SQLite.
- On Debian/Ubuntu also install `pkg-config` (only needed for some optional tooling).

## Build

```sh
cargo build            # debug build  -> target/debug/dotwatch
cargo build --release  # optimized    -> target/release/dotwatch
```

## Run

Use an isolated `HOME` so you never touch your real config while developing:

```sh
export HOME=$(mktemp -d)
mkdir -p "$HOME/test-conf"
printf 'a=1\n' > "$HOME/test-conf/app.conf"

./target/debug/dotwatch init "$HOME/test-conf"
./target/debug/dotwatch daemon &        # edit files, then ...
./target/debug/dotwatch list
./target/debug/dotwatch status
./target/debug/dotwatch undo 5
```

## Tests

```sh
cargo test             # run the test suite
cargo clippy -- -D warnings   # lints (install with: rustup component add clippy)
cargo fmt              # formatting (install with: rustup component add rustfmt)
```

Manual smoke test before opening a PR:

1. `init` a temporary directory.
2. Start the daemon, modify / add / delete a watched file.
3. Verify `list`, `status` and `diff` reflect the changes.
4. Verify `restore <id>` and `undo` produce the expected file contents (and a `.bak`).

## Code style

- Follow the existing structure: `src/main.rs` (CLI), `config.rs`, `db.rs`, `daemon.rs`,
  `snap.rs`, `commands.rs`.
- Keep functions small and readable; prefer clarity over cleverness.
- Run `cargo fmt` and make sure `cargo clippy` is clean.
- Do **not** watch or modify paths during tests that you do not own.

## Commit messages

Use clear, imperative messages, optionally with a conventional prefix
(`feat:`, `fix:`, `docs:`, `chore:`, `refactor:`).

## Submitting a pull request

1. Fork the repo and create a topic branch.
2. Make your change, add tests/docs where appropriate.
3. Ensure `cargo build`, `cargo test`, `cargo fmt --check` and `cargo clippy` pass.
4. Open a PR using the template and describe what you changed and how you tested it.

Please open an issue first for large features so we can discuss the design.

## Reporting bugs

Use the bug report template and include your `dotwatch --version`, distribution, init
system, filesystem type, and the relevant `status`/`list` output.

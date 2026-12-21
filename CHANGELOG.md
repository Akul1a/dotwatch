# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-21

First public release. A lightweight, real-time time-machine for dotfiles and config files.

### Added

- **Real-time watching** of files and directories via `notify`/inotify, with a ~300 ms
  debounce so a burst of editor writes becomes a single snapshot.
- **Content-addressed snapshots**: SHA-256 deduplication plus `zstd` compression stored in a
  local SQLite database (`~/.local/share/dotwatch/snapshots.db`).
- **Deletion tombstones** so removed files can still be restored.
- Commands:
  - `init [paths...]` — create config and database, add paths to watch.
  - `daemon` — background watcher.
  - `status [path]` — compare watched files against their last snapshot.
  - `list [path] [-n N]` — show snapshot history.
  - `diff [path]` and `diff --a <id> --b <id>` — unified diffs.
  - `restore <id>` — restore a file to a snapshot (writes a `.bak` first).
  - `undo [minutes]` — revert everything changed in the last window.
- Automatic ignoring of `.bak`, editor swap/temp files, `.git` internals and the database.
- Service files for **systemd** and **OpenRC**, plus a **runit** recipe.
- Universal `install.sh` supporting prebuilt musl binaries or building from source.
- Packaging: static musl tarballs (x86_64, aarch64), `.deb` and `.rpm`, built by the
  `release.yml` GitHub Actions workflow on `v*` tags.
- Gentoo ebuild (`contrib/gentoo/`) and Arch `PKGBUILD` (`contrib/arch/`).

[Unreleased]: https://github.com/Akul1a/dotwatch/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Akul1a/dotwatch/releases/tag/v0.1.0

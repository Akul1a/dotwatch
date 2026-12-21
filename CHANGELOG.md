# Changelog

## [0.2.1] - 2026-12-21
### Added
- `--dry-run` flag for `dotwatch prune` to preview removals.
- Storage stats in `dotwatch status` (database location, size in KiB/MiB, total snapshot count).

## [0.2.0] - 2026-12-21
### Added
- Ignore patterns (`ignore = [...]`) with glob support in `config.toml`.
- Auto-pruning to `max_snapshots_per_file` (default 50) on every capture.
- `dotwatch prune` command with `--keep`, `--older-than` and `--vacuum` options.

## [0.1.0] - 2026-12-21
- First public release.

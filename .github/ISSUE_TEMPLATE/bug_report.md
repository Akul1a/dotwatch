---
name: Bug report
about: Report a problem with dotwatch
title: "[bug] "
labels: bug
assignees: ""
---

## Describe the bug

A clear and concise description of what went wrong.

## To reproduce

Steps to reproduce the behavior:

1. Run `dotwatch ...`
2. Edit `...`
3. See error

## Expected behavior

What you expected to happen.

## Actual behavior

What actually happened. Include the exact error output if any.

## Environment

- dotwatch version (`dotwatch --version`):
- Distribution / version:
- Init system (systemd / OpenRC / runit / other):
- Rust version (if built from source, `rustc --version`):
- Filesystem (ext4 / btrfs / xfs / zfs / tmpfs):

## `dotwatch status` / `dotwatch list` output

```console
# paste relevant output here
```

## Additional context

Anything else that may help (logs from `journalctl -u dotwatch` or `/var/log/dotwatch.log`,
relevant config, etc.).

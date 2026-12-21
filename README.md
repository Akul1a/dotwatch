<div align="center">

# dotwatch

**A lightweight, real-time time-machine for your dotfiles and configs.**
Every save is a snapshot. Every mistake is one `dotwatch undo` away.

[![GitHub Release](https://img.shields.io/github/v/release/Akul1a/dotwatch?style=flat-square&color=6e56cf&cacheSeconds=300)](https://github.com/Akul1a/dotwatch/releases)
[![Build Status](https://img.shields.io/github/actions/workflow/status/Akul1a/dotwatch/release.yml?style=flat-square&label=build&cacheSeconds=300)](https://github.com/Akul1a/dotwatch/actions)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.74%2B-orange?style=flat-square&logo=rust)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-linux-lightgrey?style=flat-square&logo=linux&logoColor=white)](#installation)

</div>

---

## Why dotwatch?

You spend an afternoon tuning `~/.config/nvim/init.lua`, `~/.bashrc`, a `hyprland.conf`
or a `kitty.conf`. It finally works. Then you change *one* line, break everything, and
realize you have no idea what the working version looked like five minutes ago.

| | Manual `git` | Timeshift | **dotwatch** |
|---|---|---|---|
| Works on a single config file | ⚠️ manual `add`/`commit` | ❌ whole-system only | ✅ automatic |
| Capture on every save | ❌ you must remember | ❌ daily/hourly | ✅ **real-time (inotify)** |
| Storage footprint | small | huge (full-system) | **tiny (zstd + dedup)** |
| Roll back one file in seconds | ⚠️ `git checkout` | ❌ restore points | ✅ `dotwatch undo` |
| Runs as a light daemon | ❌ | ⚠️ heavy | ✅ **~5 MB static binary** |

`dotwatch` is a tiny background daemon that watches the files you care about. Whenever
you save one, it captures a compressed micro-snapshot into a local SQLite database. When
you break something, roll the clock back — for a single file or for everything you touched
in the last *N* minutes.

It is **not** a dotfiles manager (it does not symlink or push to git) and **not** a
full-system backup tool. It is the emergency undo button you wish your editor had for
every config on the machine.

## How it works

```
   your editor writes a file
             │
             ▼
   ┌───────────────────┐    debounce    ┌──────────────┐    compress    ┌───────────────┐
   │  inotify (notify) │ ──────────────▶│  SHA-256 dedup│ ──────────────▶│ zstd snapshot │
   └───────────────────┘   (~300 ms)     └──────────────┘                └───────┬───────┘
                                                                                │
                                                         index (path, sha, time)│
                                                                                ▼
                                                                       ┌─────────────────┐
                                                                       │  SQLite (WAL)   │
                                                                       │  ~/.local/share │
                                                                       └────────┬────────┘
                                                                                │
              dotwatch status / list / diff / restore / undo  ◀────────────────┘
```

1. **Watch** — a `notify`/inotify watcher follows the files or directories listed in your
   config.
2. **Coalesce** — bursts of writes from an editor (temp file, rename, re-write) are merged
   into one snapshot within a ~300 ms debounce window.
3. **Deduplicate** — a SHA-256 of the content is compared against the last snapshot; an
   unchanged file is never written twice.
4. **Store** — the content is compressed with `zstd` and appended to a local SQLite
   database. Deletions are recorded as tombstones, so `undo` can bring a file back.
5. **Roll back** — `restore <id>` puts a specific snapshot back; `undo [minutes]` reverts
   every file changed in the last window to its state just before that window.

Snapshots are fingerprinted and compressed, so editing the same config a hundred times
costs a hundred *small* rows, not a hundred full copies of your disk.

## Installation

### Universal installer (any distro)

```sh
git clone https://github.com/Akul1a/dotwatch.git
cd dotwatch
sudo ./install.sh          # installs to /usr/local, sets up the init service
```

`install.sh` uses a prebuilt musl binary from a release tarball if present, otherwise it
builds from source with `cargo`. Flags: `--prefix DIR`, `--no-service`, `--yes`.

### Gentoo

An ebuild is provided in [`contrib/gentoo/`](contrib/gentoo/dotwatch-0.1.0.ebuild). Drop
it into a local overlay and emerge it:

```sh
mkdir -p /etc/portage/repos.conf
# ...point a local overlay dir at contrib/, or copy the ebuild into your existing overlay:
#   <your-overlay>/app-admin/dotwatch/dotwatch-0.1.0.ebuild
emerge --ask app-admin/dotwatch
rc-update add dotwatch default
rc-service dotwatch start
```

Prefer a plain `cargo` build without Portage?

```sh
cargo install --locked --path .
```

### Arch Linux

```sh
# PKGBUILD provided in contrib/arch/
cd contrib/arch
makepkg -si
sudo systemctl enable --now dotwatch     # or use the OpenRC/runit unit
```

### Debian / Ubuntu

Download the `.deb` from the [latest release](https://github.com/Akul1a/dotwatch/releases):

```sh
sudo apt install ./dotwatch_0.1.0_amd64.deb
sudo systemctl enable --now dotwatch
```

### Fedora / RHEL

Download the `.rpm` from the [latest release](https://github.com/Akul1a/dotwatch/releases):

```sh
sudo dnf install ./dotwatch-0.1.0-1.x86_64.rpm
sudo systemctl enable --now dotwatch
```

### From source (any distro)

```sh
cargo build --release
sudo install -m 0755 target/release/dotwatch /usr/local/bin/dotwatch
```

## Quick start

```sh
# 1. Create the config + database and start watching a directory
dotwatch init ~/.config ~/.bashrc

# 2. Run the watcher (as a service, or manually in the foreground)
dotwatch daemon

# 3. Edit some files ... then look at the history
dotwatch list ~/.bashrc
dotwatch status
```

## Commands

| Command | Description |
|---|---|
| `dotwatch init [paths...]` | Create the config and database, optionally adding paths to watch. |
| `dotwatch daemon` | Run the background watcher (foreground process, managed by an init system). |
| `dotwatch status [path]` | Show whether watched files match their last snapshot (`ok` / `dirty` / `gone` / `new`). |
| `dotwatch list [path] [-n N]` | Show snapshot history (id, time, size, event, hash). |
| `dotwatch diff [path]` | Unified diff of the last snapshot against the current file. |
| `dotwatch diff --a <id> --b <id>` | Unified diff between any two snapshots. |
| `dotwatch restore <id>` | Restore a file to a given snapshot (writes a `.bak` first). |
| `dotwatch undo [minutes]` | Revert every file changed in the last *N* minutes (default 5). |

## Examples

**`dotwatch status` — what changed since the last snapshot?**

```console
$ dotwatch status
[ok]    /home/me/.config/kitty/kitty.conf (snapshot #41)
[dirty] /home/me/.config/nvim/init.lua (differs from snapshot #39)
[gone]  /home/me/.bashrc (deleted, last #12)
```

**`dotwatch list` — the history of one file**

```console
$ dotwatch list ~/.config/nvim/init.lua
   ID  TIME                     SIZE  EVENT    SHA         PATH
   41  2026-12-20 18:22:07    12 KiB  modified  a1b2c3d4e5  /home/me/.config/nvim/init.lua
   39  2026-12-20 18:14:51    11 KiB  modified  9f8e7d6c5b  /home/me/.config/nvim/init.lua
   12  2026-12-19 09:03:10    10 KiB  initial  0a1b2c3d4e  /home/me/.config/nvim/init.lua
```

**`dotwatch diff` — exactly what you changed**

```console
$ dotwatch diff ~/.config/nvim/init.lua
--- snapshot #41
+++ current
@@ -12,7 +12,7 @@
 vim.opt.number = true
 vim.opt.relativenumber = true
-vim.opt.tabstop = 2
+vim.opt.tabstop = 4
 vim.opt.shiftwidth = 2
```

**`dotwatch undo` — break glass, roll back the last few minutes**

```console
$ dotwatch undo 10
restored /home/me/.config/nvim/init.lua to snapshot #41
restored /home/me/.config/kitty/kitty.conf to snapshot #40
undo complete: 2 path(s) reverted
```

## Configuration

`dotwatch init` writes `~/.config/dotwatch/config.toml`:

```toml
# Optional: override the SQLite location (defaults to ~/.local/share/dotwatch/snapshots.db)
# db_path = "~/.local/share/dotwatch/snapshots.db"

watches = [
    "/home/me/.config",
    "/home/me/.bashrc",
    "/home/me/.gitconfig",
]
```

Directories are watched recursively. Snapshots live in a single SQLite database, so the
whole history is one file you can copy or move between machines.

## Init systems setup

Ready-to-use service files ship in [`contrib/`](contrib/).

**systemd** — [`contrib/systemd/dotwatch.service`](contrib/systemd/dotwatch.service)

```sh
sudo cp contrib/systemd/dotwatch.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now dotwatch
journalctl -u dotwatch -f
```

**OpenRC** — [`contrib/openrc/dotwatch`](contrib/openrc/dotwatch)

```sh
sudo cp contrib/openrc/dotwatch /etc/init.d/dotwatch
sudo chmod +x /etc/init.d/dotwatch
sudo rc-update add dotwatch default
sudo rc-service dotwatch start
```

**runit** — create `/etc/sv/dotwatch/run`:

```sh
#!/bin/sh
exec 2>&1
exec dotwatch daemon
```

```sh
sudo chmod +x /etc/sv/dotwatch/run
sudo ln -s /etc/sv/dotwatch /var/service/dotwatch
```

## Troubleshooting

**`OS file watch limit reached` / the daemon stops seeing events.**

inotify allocates one watch descriptor per directory. On large trees (e.g. watching a big
`~/.config` with `node_modules` inside), raise the limit:

```sh
# temporary
sudo sysctl fs.inotify.max_user_watches=524288

# permanent (systemd)
echo 'fs.inotify.max_user_watches=524288' | sudo tee /etc/sysctl.d/99-dotwatch.conf
sudo sysctl --system

# permanent (OpenRC)
echo 'fs.inotify.max_user_watches=524288' | sudo tee /etc/sysctl.d/99-dotwatch.conf
sudo sysctl --system
```

**The daemon logs "skipping missing path".**

The path in `config.toml` did not exist when the daemon started. Create it, or re-run
`dotwatch init <path>` to refresh the config.

**`datetime` shows an unexpected timezone.**

Snapshot timestamps are stored as Unix time and rendered in the local timezone at display
time, so history stays correct even if your `TZ` changes.

**I want to start over.**

Stop the daemon, then remove `~/.local/share/dotwatch/` (history) and/or
`~/.config/dotwatch/config.toml` (settings). Nothing else on the system is touched.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Bug reports and feature requests are welcome via
the issue templates. Licensed under [MIT](LICENSE) © 2026 Akul1a.

#!/bin/sh
# Universal installer for dotwatch.
#
# Installs a prebuilt binary from the release tarball if one is present next to
# this script, otherwise builds from source with cargo. Then installs the init
# system unit (systemd or OpenRC) and optionally initializes the config.
#
# Usage:  ./install.sh [--prefix DIR] [--no-service] [--yes]

set -eu

PREFIX="/usr/local"
WITH_SERVICE=1
ASSUME_YES=0

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) PREFIX="$2"; shift 2 ;;
        --prefix=*) PREFIX="${1#*=}"; shift ;;
        --no-service) WITH_SERVICE=0; shift ;;
        --yes|-y) ASSUME_YES=1; shift ;;
        -h|--help)
            echo "Usage: $0 [--prefix DIR] [--no-service] [--yes]"
            exit 0
            ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
BINDIR="$PREFIX/bin"

log() { printf '==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

need_root() {
    if [ "$(id -u)" -ne 0 ]; then
        die "installing to $PREFIX needs root; re-run with sudo"
    fi
}

detect_arch() {
    case "$(uname -m)" in
        x86_64|amd64) echo "x86_64" ;;
        aarch64|arm64) echo "aarch64" ;;
        *) echo "unknown" ;;
    esac
}

install_binary() {
    arch=$(detect_arch)
    candidate="$SCRIPT_DIR/dotwatch-$arch-unknown-linux-musl"
    [ -f "$candidate" ] || candidate="$SCRIPT_DIR/dotwatch"

    tmp_binary=""
    if [ -f "$candidate" ]; then
        log "using prebuilt binary: $candidate"
        tmp_binary="$candidate"
    else
        log "no prebuilt binary found, building from source"
        command -v cargo >/dev/null 2>&1 || die "cargo not found; install Rust or use a release tarball"
        ( cd "$SCRIPT_DIR" && cargo build --release )
        tmp_binary="$SCRIPT_DIR/target/release/dotwatch"
    fi

    [ -f "$tmp_binary" ] || die "binary not found at $tmp_binary"
    mkdir -p "$BINDIR" || need_root
    install -m 0755 "$tmp_binary" "$BINDIR/dotwatch"
    log "installed $BINDIR/dotwatch"
}

install_service() {
    [ "$WITH_SERVICE" -eq 1 ] || { log "skipping service install"; return; }
    if command -v systemctl >/dev/null 2>&1; then
        has_systemd=1
    else
        has_systemd=0
    fi

    if [ "$has_systemd" -eq 1 ]; then
        log "installing systemd unit"
        install -m 0644 "$SCRIPT_DIR/contrib/systemd/dotwatch.service" \
            /etc/systemd/system/dotwatch.service
        systemctl daemon-reload
        log "enable with: systemctl enable --now dotwatch"
    elif command -v rc-update >/dev/null 2>&1; then
        log "installing OpenRC service"
        install -m 0755 "$SCRIPT_DIR/contrib/openrc/dotwatch" /etc/init.d/dotwatch
        log "enable with: rc-update add dotwatch default && rc-service dotwatch start"
    else
        log "no supported init system found; skipped service install"
    fi
}

maybe_init() {
    if [ "$ASSUME_YES" -eq 1 ]; then
        return
    fi
    printf 'Initialize a dotwatch config now and add ~/.config? [y/N] '
    read -r answer || answer="n"
    case "$answer" in
        y|Y)
            sudo -u "${SUDO_USER:-$USER}" "$BINDIR/dotwatch" init "$HOME/.config" || true
            ;;
        *) log "skipped init; run: dotwatch init ~/.config" ;;
    esac
}

need_root
install_binary
install_service
maybe_init
log "done"

# Copyright 2026 Akul1a
# Distributed under the terms of the MIT License

EAPI=8

inherit cargo

DESCRIPTION="Lightweight real-time dotfiles time-machine for Linux written in Rust"
HOMEPAGE="https://github.com/Akul1a/dotwatch"
SRC_URI="https://github.com/Akul1a/dotwatch/archive/refs/tags/v${PV}.tar.gz -> ${P}.tar.gz"

LICENSE="MIT"
SLOT="0"
KEYWORDS="~amd64 ~arm64"

DEPEND=""
RDEPEND=""

# cargo.eclass: fetch and vendor crate dependencies from Cargo.lock.
# Regenerate with `cargo ebuild` (from dev-util/cargo-ebuild) if dependencies change.
QA_FLAGS_IGNORED="usr/bin/${PN}"

src_install() {
	cargo_src_install

	newinitd "${FILESDIR}/${PN}.initd" "${PN}"
}

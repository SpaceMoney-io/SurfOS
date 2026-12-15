#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
python3 scripts/build_theme_assets.py --check
python3 scripts/validate.py
bash -n scripts/*.sh os/usr/libexec/surfos-firstboot os/etc/greenboot/check/required.d/01-surfos.sh
cargo fmt --check --manifest-path components/Cargo.toml --all
cargo test --locked --manifest-path components/Cargo.toml --workspace
cargo clippy --locked --manifest-path components/Cargo.toml --workspace --all-targets -- -D warnings
echo "SurfOS checks passed"
